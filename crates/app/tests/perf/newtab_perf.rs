use crate::common::*;
use crate::general::frame;
use iron_sheets::command::Command;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn photo(w: u32, h: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 27;
        image::Rgb([
            (x * 255 / w) as u8 ^ n as u8,
            (y * 255 / h) as u8,
            ((x ^ y) & 0xff) as u8,
        ])
    })
}

fn write_images(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut out = Vec::new();
    let mut put = |name: &'static str, file: &str, w: u32, h: u32| {
        let p = dir.join(file);
        photo(w, h).save(&p).expect("encode");
        out.push((name, p));
    };
    put("small png 800x600", "small.png", 800, 600);
    put("photo jpeg 6000x4000", "photo.jpg", 6000, 4000);
    put("big png 6000x4000", "big.png", 6000, 4000);
    put("portrait jpeg 3000x4000", "portrait.jpg", 3000, 4000);
    #[cfg(feature = "image-extra")]
    put("webp 4000x3000", "pic.webp", 4000, 3000);
    #[cfg(feature = "svg")]
    {
        let p = dir.join("pic.svg");
        std::fs::write(
            &p,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="6000" height="4000"><rect width="6000" height="4000" fill="#1971c2"/><circle cx="3000" cy="2000" r="1500" fill="#ffc9c9"/></svg>"##,
        )
        .expect("write");
        out.push(("svg 6000x4000", p));
    }
    out
}

fn until_shown(h: &mut H, p: &Path) -> Duration {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        frame(h, vec![]);
        if h.state_mut().app().state.ui.newtab.shown.as_deref() == Some(p) {
            return t.elapsed();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("{} never shown", p.display());
}

fn new_tab(h: &mut H) {
    let st = &mut h.state_mut().app().state;
    st.ui.newtab.shown = None;
    st.commands.push(Command::NewTab);
}

#[test]
fn perf_newtab_background_image() {
    let fx = Fx::new();
    let dir = fx.dir.path().join("bg");
    std::fs::create_dir_all(&dir).expect("dir");
    let images = write_images(&dir);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }
    let mut worst = Duration::ZERO;
    for (name, p) in &images {
        let st = &mut h.state_mut().app().state;
        st.config.newtab_images = vec![p.display().to_string()];
        st.touch_config();
        new_tab(&mut h);
        let cold = until_shown(&mut h, p);
        new_tab(&mut h);
        let warm = until_shown(&mut h, p);
        let st = &mut h.state_mut().app().state;
        st.config
            .newtab_images
            .push(images[0].1.display().to_string());
        st.config.newtab_image_pick = p.display().to_string();
        st.touch_config();
        new_tab(&mut h);
        let edited = until_shown(&mut h, p);
        let st = &mut h.state_mut().app().state;
        st.config.newtab_image_pick.clear();
        worst = worst.max(cold);
        eprintln!(
            "PERF newtab image {name}: cold {:.1} ms, warm {:.1} ms, after a list edit {:.1} ms",
            cold.as_secs_f64() * 1e3,
            warm.as_secs_f64() * 1e3,
            edited.as_secs_f64() * 1e3
        );
        assert!(
            edited < Duration::from_millis(100),
            "a list edit keeps the decoded image"
        );
        if name.starts_with("svg") {
            assert!(
                cold < Duration::from_millis(200),
                "a textless SVG loads no system fonts"
            );
        }
    }
    eprintln!(
        "PERF newtab image worst cold {:.1} ms",
        worst.as_secs_f64() * 1e3
    );
}

#[test]
fn perf_newtab_image_folder_and_prefetch() {
    let fx = Fx::new();
    let dir = fx.dir.path().join("bg");
    std::fs::create_dir_all(&dir).expect("dir");
    for i in 0..300 {
        photo(64, 48)
            .save(dir.join(format!("{i:03}.png")))
            .expect("encode");
    }
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.newtab_images = vec![dir.display().to_string()];
    let t = Instant::now();
    let mut h = harness(o);
    while h.state_mut().app().state.ui.newtab.shown.is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "never shown");
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(1));
    }
    eprintln!(
        "PERF newtab image folder of 300: first image {:.1} ms after the app starts",
        t.elapsed().as_secs_f64() * 1e3
    );
    let big = fx.dir.path().join("big");
    std::fs::create_dir_all(&big).expect("dir");
    for i in 0..6 {
        photo(4000, 3000)
            .save(big.join(format!("{i}.jpg")))
            .expect("encode");
    }
    let st = &mut h.state_mut().app().state;
    st.config.newtab_images = vec![big.display().to_string()];
    st.touch_config();
    let mut times = Vec::new();
    for _ in 0..12 {
        wait_background_idle(&mut h);
        new_tab(&mut h);
        let t = Instant::now();
        while h.state_mut().app().state.ui.newtab.shown.is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "never shown");
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(1));
        }
        times.push(t.elapsed());
    }
    times.sort();
    assert!(
        times[times.len() / 2] < Duration::from_millis(50),
        "the next pick is decoded ahead"
    );
    eprintln!(
        "PERF newtab image folder of 6 photos 4000x3000, next new tab: {}",
        crate::general::stats(times)
    );
}
