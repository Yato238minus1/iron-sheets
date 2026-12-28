use super::super::mermaid::{Context, Syntax};
use super::super::mermaid_render;
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn fake(dir: &Path, picture: &[u8]) -> Program {
    std::fs::write(dir.join("out"), picture).unwrap();
    let path = dir.join("d2");
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 0.12.0 && exit\ncat > /dev/null\necho x >> '{0}/runs'\ncat '{0}/out'\n",
        dir.display()
    );
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    Program {
        path: path.to_string_lossy().into_owned(),
        always: false,
    }
}

fn runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("runs")).map_or(0, |s| s.lines().count())
}

fn job(src: &str, program: Option<Program>) -> Job {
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
            program,
            ..Default::default()
        },
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let i = image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255]));
    i.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn gif() -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = image::codecs::gif::GifEncoder::new(&mut out);
    for c in [10, 200, 90] {
        let i = image::RgbaImage::from_pixel(40, 20, image::Rgba([c, 0, 0, 255]));
        let delay = image::Delay::from_numer_denom_ms(100, 1);
        e.encode_frame(image::Frame::from_parts(i, 0, 0, delay))
            .unwrap();
    }
    drop(e);
    out
}

#[test]
fn it_draws_only_what_the_built_in_version_cannot_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = fake(dir.path(), &png(80, 60));
    let r = mermaid_render::render(&job("a -> b", Some(p.clone()))).unwrap();
    assert!(!r.text.labels.is_empty() && runs(dir.path()) == 0);
    let r = mermaid_render::render(&job("a.shape: port", Some(p.clone()))).unwrap();
    assert_eq!((r.dims, runs(dir.path())), ([40, 30], 1));
    p.always = true;
    let r = mermaid_render::render(&job("a -> b", Some(p))).unwrap();
    assert_eq!((r.dims, runs(dir.path())), ([40, 30], 2));
}

#[test]
fn its_animation_plays() {
    let dir = tempfile::tempdir().unwrap();
    let p = fake(dir.path(), &gif());
    let src = "a -> b: {style.animated: true}\nc.shape: port";
    let r = mermaid_render::render(&job(src, Some(p))).unwrap();
    let film = r.extras.film.unwrap();
    assert_eq!(film.period(), 300 * NS_PER_MS);
    assert_eq!(film.next_change(130 * NS_PER_MS), 70 * NS_PER_MS);
    let red = |at: u64| film.paint(at * NS_PER_MS, 40).unwrap().pixels()[0].r();
    assert!(red(0) < 50 && red(150) > 150 && red(250) < 150 && red(300) < 50);
}

#[test]
fn a_broken_answer_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let p = fake(dir.path(), b"\x89PNG nothing");
    assert!(mermaid_render::render(&job("a.shape: port", Some(p))).is_err());
    let text = offer("1:1: shape: port");
    assert!(text.lines().count() == 1 && text.contains("Settings"));
}
