use super::super::d2_export::{Format, Request, export};
use super::large::files_in;
use super::tests::{MS, TOUR, job, still};
use super::*;
use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::{AnimationDecoder, Delay, Frame, Rgba, RgbaImage};
use std::path::Path;

const COLORS: [[u8; 3]; 3] = [[220, 0, 0], [0, 180, 0], [0, 0, 220]];

fn paper(color: [u8; 3], [w, h]: [u32; 2]) -> RgbaImage {
    RgbaImage::from_pixel(w, h, Rgba([color[0], color[1], color[2], 255]))
}

fn gif(repeat: Option<Repeat>, delays: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut to = GifEncoder::new(&mut out);
    if let Some(r) = repeat {
        to.set_repeat(r).unwrap();
    }
    for (i, ms) in delays.iter().enumerate() {
        let delay = Delay::from_numer_denom_ms(*ms, 1);
        let img = paper(COLORS[i % 3], [40, 40]);
        to.encode_frame(Frame::from_parts(img, 0, 0, delay))
            .unwrap();
    }
    drop(to);
    out
}

pub(super) fn three_colors() -> Vec<u8> {
    gif(Some(Repeat::Infinite), &[70, 130, 90])
}

fn encoded(img: &RgbaImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, b| {
        (0..8).fold(c ^ u32::from(*b), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
        })
    })
}

fn apng(turns: u32, delays: &[u16]) -> Vec<u8> {
    let chunk = |name: &[u8], data: &[u8]| {
        let named = [name, data].concat();
        let sum = crc(&named).to_be_bytes();
        [&(data.len() as u32).to_be_bytes()[..], &named, &sum].concat()
    };
    let mut out = Vec::new();
    let mut order = 0u32;
    for (i, ms) in delays.iter().enumerate() {
        let png = encoded(&paper(COLORS[i % 3], [40, 40]), image::ImageFormat::Png);
        if i == 0 {
            out.extend(&png[..33]);
            let all = [(delays.len() as u32).to_be_bytes(), turns.to_be_bytes()];
            out.extend(chunk(b"acTL", all.as_flattened()));
        }
        let mut control: Vec<u8> = [order, 40, 40, 0, 0].map(u32::to_be_bytes).concat();
        control.extend([ms.to_be_bytes(), 1000u16.to_be_bytes()].as_flattened());
        control.extend([0, 0]);
        out.extend(chunk(b"fcTL", &control));
        order += 1;
        let at = png.windows(4).position(|w| w == b"IDAT").unwrap();
        let len = u32::from_be_bytes(png[at - 4..at].try_into().unwrap()) as usize;
        let data = &png[at + 4..at + 4 + len];
        if i == 0 {
            out.extend(chunk(b"IDAT", data));
        } else {
            out.extend(chunk(b"fdAT", &[&order.to_be_bytes()[..], data].concat()));
            order += 1;
        }
    }
    out.extend(chunk(b"IEND", &[]));
    out
}

fn webp(turns: u16, delays: &[u32]) -> Vec<u8> {
    let chunk = |name: &[u8], data: &[u8]| {
        let size = (data.len() as u32).to_le_bytes();
        [name, &size, data, &[0][..data.len() % 2]].concat()
    };
    let u24 = |n: u32| n.to_le_bytes()[..3].to_vec();
    let mut body = b"WEBP".to_vec();
    body.extend(chunk(
        b"VP8X",
        &[&[2, 0, 0, 0][..], &u24(39), &u24(39)].concat(),
    ));
    let start = [&[0; 4][..], &turns.to_le_bytes()].concat();
    body.extend(chunk(b"ANIM", &start));
    for (i, ms) in delays.iter().enumerate() {
        let img = encoded(&paper(COLORS[i % 3], [40, 40]), image::ImageFormat::WebP);
        let head = [u24(0), u24(0), u24(39), u24(39), u24(*ms), vec![0]].concat();
        body.extend(chunk(b"ANMF", &[&head[..], &img[12..]].concat()));
    }
    chunk(b"RIFF", &body)
}

fn drawn(dir: &Path, j: &Job) -> Rendered {
    let stop = CancellationToken::default();
    super::draw(j, &files_in(dir), (&stop, &stop), |_| 1.0).unwrap()
}

fn color(i: &ColorImage) -> Option<usize> {
    let count = |c: &[u8; 3]| {
        let near = |p: &&Color32| (0..3).all(|k| p[k].abs_diff(c[k]) < 60);
        i.pixels().iter().filter(near).count()
    };
    (0..3)
        .filter(|c| count(&COLORS[*c]) > 300)
        .max_by_key(|c| count(&COLORS[*c]))
}

fn seen(r: &Rendered, ms: u64) -> Option<usize> {
    let f = r.extras.film.as_ref().unwrap();
    color(&f.paint(ms * MS, r.image.width() as u32).unwrap())
}

const PICTURE: &str = "a: \"\" {shape: image; icon: ./p.gif; width: 80; height: 80}\n";

#[test]
fn a_picture_that_moves_by_itself_keeps_its_own_time() {
    let t = tempfile::tempdir().unwrap();
    let kinds = [
        ("p.gif", gif(Some(Repeat::Infinite), &[100, 300, 50])),
        ("p.png", apng(0, &[100, 300, 50])),
        ("p.webp", webp(0, &[100, 300, 50])),
    ];
    for (name, data) in kinds {
        std::fs::write(t.path().join(name), data).unwrap();
        for shape in ["shape: image; ", "label: b; shape: oval; "] {
            let src = format!("a: \"\" {{{shape}icon: ./{name}; width: 90; height: 90}}\n");
            let r = drawn(t.path(), &job(&src));
            assert_eq!(color(&r.image), Some(0), "{name}");
            let f = r.extras.film.clone().unwrap();
            for (at, frame, next) in [
                (0, 0, 100),
                (99, 0, 1),
                (100, 1, 300),
                (399, 1, 1),
                (400, 2, 50),
                (450, 0, 100),
                (45_000_020, 0, 80),
            ] {
                assert_eq!(seen(&r, at), Some(frame), "{name} {shape} {at}");
                assert_eq!(f.next_change(at * MS), next * MS, "{name} {shape} {at}");
            }
            let quiet = drawn(t.path(), &still(&src));
            assert!(quiet.extras.film.is_none());
            assert_eq!(color(&quiet.image), Some(0));
        }
    }
}

#[test]
fn a_picture_that_ends_rests_on_its_last_frame() {
    let t = tempfile::tempdir().unwrap();
    let delays = [100, 100, 100];
    let kinds = [
        ("once.gif", gif(None, &delays), 1),
        ("again.gif", gif(Some(Repeat::Finite(1)), &delays), 2),
        ("two.png", apng(2, &[100; 3]), 2),
        ("two.webp", webp(2, &delays), 2),
    ];
    for (name, data, turns) in kinds {
        std::fs::write(t.path().join(name), data).unwrap();
        let r = drawn(
            t.path(),
            &job(&format!("a: \"\" {{shape: image; icon: ./{name}}}\n")),
        );
        let f = r.extras.film.clone().unwrap();
        let end = turns * 300;
        assert_eq!(seen(&r, end - 300), Some(0), "{name}");
        assert_eq!(f.next_change((end - 1) * MS), MS, "{name}");
        assert!(f.next_change(end * MS) > 1 << 48, "{name} asks no more");
        assert_eq!(seen(&r, end + 120), Some(2), "{name}");
    }
}

#[test]
fn a_hurried_frame_stays_as_long_as_in_a_browser() {
    let t = tempfile::tempdir().unwrap();
    let data = gif(Some(Repeat::Infinite), &[0, 10, 20]);
    std::fs::write(t.path().join("p.gif"), data).unwrap();
    let f = drawn(t.path(), &job(PICTURE)).extras.film.unwrap();
    let next = [0, 100, 200].map(|at| f.next_change(at * MS) / MS);
    assert_eq!(next, [100, 100, 20]);
}

#[test]
fn a_moving_picture_runs_on_through_boards_and_changes() {
    let t = tempfile::tempdir().unwrap();
    let data = gif(Some(Repeat::Infinite), &[70, 130, 90]);
    std::fs::write(t.path().join("p.gif"), data).unwrap();
    let board = "{shape: image; icon: ./p.gif; width: 90; height: 90}";
    let steps = format!("{TOUR}a: \"\" {board}\nsteps: {{1: {{b}}; 2: {{b -> c}}}}\n");
    let layers =
        format!("{TOUR}x: \"\" {board}\nx.link: layers.in\nlayers: {{in: {{y: \"\" {board}}}}}\n");
    for src in [steps, layers] {
        let r = drawn(t.path(), &job(&src));
        assert_eq!(r.text.note, None);
        let f = r.extras.film.clone().unwrap();
        let mut mixed = 0;
        for at in (0..f.period() / MS).step_by(35) {
            let frame = [70, 200, 290].iter().position(|e| at % 290 < *e);
            let img = f.paint(at * MS, r.image.width() as u32).unwrap();
            match color(&img) {
                None => mixed += 1,
                shown => assert_eq!(shown, frame, "{at} of {}", f.period() / MS),
            }
            let next = f.next_change(at * MS) / MS;
            assert!(next <= [70, 200, 290][frame.unwrap()] - at % 290);
        }
        assert!(mixed < 3, "{mixed} pictures are half another board");
        for (i, s) in f.stops().iter().enumerate() {
            let way = f.open(i, Open::Stay);
            let stay = way.parts().1[0].start;
            let looks = [stay, s.arrive].map(|at| color(&f.paint(at, 400).unwrap()));
            assert_eq!(looks[0], looks[1], "board {i}");
        }
    }
}

fn exported(dir: &Path, src: &str, format: Format) -> Vec<u8> {
    let out = dir.join(format!("out.{}", format.extension()));
    let done = export(&Request {
        source: src.into(),
        files: files_in(dir),
        format,
        defaults: Default::default(),
        out: out.clone(),
        ffmpeg: None,
        cancel: CancellationToken::default(),
    });
    done.unwrap();
    std::fs::read(out).unwrap()
}

#[test]
fn an_animated_drawing_stays_whole_in_an_exported_svg() {
    let t = tempfile::tempdir().unwrap();
    let svg = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40'><defs><marker id='m'/></defs><style>@keyframes k{to{opacity:0}} rect{animation:k 1s infinite}</style><rect width='40' height='40' fill='#dc0000'><animate attributeName='x' from='0' to='9' dur='1s'/></rect></svg>";
    std::fs::write(t.path().join("p.svg"), svg).unwrap();
    let src = PICTURE.replace("p.gif", "p.svg");
    let r = drawn(t.path(), &job(&src));
    assert_eq!(color(&r.image), Some(0), "at rest");
    assert!(r.extras.film.is_some());
    let made = String::from_utf8(exported(t.path(), &src, Format::Svg)).unwrap();
    assert!(made.contains(&base64_of(svg.as_bytes())), "{made}");
}

const DRAWING: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40'><rect width='40' height='40' fill='#0000dc'><animate attributeName='fill' values='#dc0000;#00b400' calcMode='discrete' dur='0.6s' repeatCount='indefinite'/></rect></svg>";

#[test]
fn an_animated_drawing_moves_in_the_app_and_in_an_exported_gif() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("p.svg"), DRAWING).unwrap();
    let src = PICTURE.replace("p.gif", "p.svg");
    let r = drawn(t.path(), &job(&src));
    assert_eq!(
        color(&r.image),
        Some(2),
        "at rest it looks as without motion"
    );
    let quiet = drawn(t.path(), &still(&src));
    assert!(quiet.extras.film.is_none());
    assert_eq!(r.image, quiet.image);
    let f = r.extras.film.clone().unwrap();
    for (at, want) in [(1, 0), (299, 0), (301, 1), (599, 1), (601, 0), (60_301, 1)] {
        assert_eq!(seen(&r, at), Some(want), "{at}");
    }
    assert_eq!(f.next_change(10 * MS), 290 * MS);
    let made = exported(t.path(), &src, Format::Gif);
    let frames = GifDecoder::new(std::io::Cursor::new(made)).unwrap();
    let frames = frames.into_frames().collect_frames().unwrap();
    let shown = frames.iter().map(|f| {
        let img = f.buffer();
        let size = [img.width() as usize, img.height() as usize];
        color(&ColorImage::from_rgba_unmultiplied(size, img))
    });
    assert_eq!(shown.collect::<Vec<_>>(), [Some(0), Some(1)]);
    let quiet = DRAWING.replace("animate ", "desc ");
    std::fs::write(t.path().join("p.svg"), quiet).unwrap();
    assert!(drawn(t.path(), &job(&src)).extras.film.is_none());
}

#[test]
fn a_stopped_drawing_is_not_remembered_as_a_failure() {
    use super::super::d2_moving::{Budget, moving};
    let svg = DRAWING.replace("0.6s", "0.7s");
    let stop = CancellationToken::default();
    stop.cancel();
    assert!(moving(svg.as_bytes(), 64.0, &mut Budget::new(&stop)).is_none());
    let go = CancellationToken::default();
    assert!(moving(svg.as_bytes(), 64.0, &mut Budget::new(&go)).is_some());
}

#[test]
fn an_export_that_moves_has_the_moving_picture() {
    let t = tempfile::tempdir().unwrap();
    let data = gif(Some(Repeat::Infinite), &[200, 200, 200]);
    std::fs::write(t.path().join("p.gif"), &data).unwrap();
    let made = exported(t.path(), PICTURE, Format::Gif);
    let frames = GifDecoder::new(std::io::Cursor::new(made)).unwrap();
    let frames = frames.into_frames().collect_frames().unwrap();
    let length = |f: &Frame| f.delay().numer_denom_ms().0;
    assert_eq!(frames.iter().map(length).sum::<u32>(), 600);
    assert_eq!(frames.len(), 3);
    let svg = String::from_utf8(exported(t.path(), PICTURE, Format::Svg)).unwrap();
    assert!(
        svg.contains(&base64_of(&data)),
        "the file itself is in the SVG"
    );
}

fn base64_of(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let whole = data.as_chunks::<3>().0.iter();
    let four = whole.flat_map(|c| {
        let n = u32::from_be_bytes([0, c[0], c[1], c[2]]);
        [18, 12, 6, 0].map(|s| char::from(ABC[(n >> s) as usize & 63]))
    });
    four.collect()
}

#[test]
fn a_hostile_picture_shows_its_first_frame() {
    let t = tempfile::tempdir().unwrap();
    let many = gif(Some(Repeat::Infinite), &[20; 2500]);
    let large = {
        let mut out = Vec::new();
        let mut to = GifEncoder::new(&mut out);
        for c in COLORS {
            let img = paper(c, [2200, 2200]);
            to.encode_frame(Frame::new(img)).unwrap();
        }
        drop(to);
        out
    };
    let mut wide = gif(Some(Repeat::Infinite), &[50; 3]);
    let second = wide.iter().rposition(|b| *b == 0x2c).unwrap();
    wide[second + 5..second + 9].copy_from_slice(&[0xff; 4]);
    let mut cut = gif(Some(Repeat::Infinite), &[50; 3]);
    let third = cut.windows(3).rposition(|w| w == [0x21, 0xf9, 4]).unwrap();
    cut.truncate(third + 60);
    for (name, data) in [("many", many), ("large", large)] {
        std::fs::write(t.path().join("p.gif"), data).unwrap();
        let began = Instant::now();
        let r = drawn(t.path(), &job(PICTURE));
        assert!(r.extras.film.is_none(), "{name}");
        assert_eq!(color(&r.image), Some(0), "{name}");
        assert!(began.elapsed() < Duration::from_secs(8), "{name}");
    }
    std::fs::write(t.path().join("p.gif"), wide).unwrap();
    let r = drawn(t.path(), &job(PICTURE));
    assert_eq!(color(&r.image), Some(0), "a frame of 65535 x 65535");
    std::fs::write(t.path().join("p.gif"), cut).unwrap();
    let r = drawn(t.path(), &job(PICTURE));
    let turn = [0, 50, 100].map(|at| seen(&r, at));
    assert_eq!(turn, [Some(0), Some(1), Some(0)], "a file that ends early");
}

#[test]
fn many_large_gifs_all_have_a_place() {
    let mut data = Vec::new();
    let mut to = GifEncoder::new(&mut data);
    for c in COLORS {
        to.encode_frame(Frame::new(paper(c, [1920, 1080]))).unwrap();
    }
    drop(to);
    let t = tempfile::tempdir().unwrap();
    let mut wanted = std::collections::BTreeMap::new();
    for i in 0..5 {
        let name = format!("./{i}.gif");
        std::fs::write(t.path().join(&name), &data).unwrap();
        wanted.insert(name, 100.0);
    }
    let files = files_in(t.path());
    let stop = CancellationToken::default();
    for motion in [false, true] {
        let got =
            super::super::d2_images::load(&wanted, &*files, None, motion.then_some(&stop)).unwrap();
        assert_eq!(got.len(), 5, "motion {motion}");
    }
}

#[test]
fn a_picture_that_plays_once_begins_with_the_board_that_brings_it() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("p.gif"), gif(None, &[300, 300, 300])).unwrap();
    let picture = "{shape: image; icon: ./p.gif; width: 90; height: 90}";
    let src = format!("{TOUR}b\nsteps: {{1: {{c}}; 2: {{a: \"\" {picture}}}}}\n");
    let r = drawn(t.path(), &job(&src));
    let f = r.extras.film.clone().unwrap();
    let last = f.stops().last().unwrap();
    let mut shown: Vec<usize> = (last.arrive / MS..last.end / MS)
        .step_by(50)
        .filter_map(|at| seen(&r, at))
        .collect();
    shown.dedup();
    assert!(shown.ends_with(&[1, 2]), "{shown:?}");
}

#[test]
fn a_picture_that_was_too_much_is_not_read_again_at_once() {
    use super::super::d2_moving::{Budget, moving};
    let many = gif(Some(Repeat::Infinite), &[20; 2100]);
    assert!(moving(&many, 64.0, &mut Budget::new(&CancellationToken::default())).is_none());
    let began = Instant::now();
    assert!(moving(&many, 64.0, &mut Budget::new(&CancellationToken::default())).is_none());
    assert!(began.elapsed() < Duration::from_millis(20));
}

#[test]
fn a_picture_without_time_is_not_remembered_as_a_failure() {
    use super::super::d2_moving::{Budget, moving};
    let data = gif(Some(Repeat::Infinite), &[110, 120]);
    let mut late = Budget::new(&CancellationToken::default());
    late.until = Instant::now();
    assert!(moving(&data, 64.0, &mut late).is_none());
    assert!(moving(&data, 64.0, &mut Budget::new(&CancellationToken::default())).is_some());
}

#[test]
fn a_gif_says_how_often_it_plays() {
    let said = |name: &[u8], n: [u8; 2]| [b"GIF89a", name, &[3, 1], &n, &[0]].concat();
    for name in super::super::d2_moving::GIF_LOOPS {
        let turns = |n| super::super::d2_moving::gif_turns(&said(name, n));
        assert_eq!(turns([0, 0]), None);
        assert_eq!(turns([2, 1]), Some(259));
    }
    assert_eq!(super::super::d2_moving::gif_turns(b"GIF89a"), Some(1));
}
