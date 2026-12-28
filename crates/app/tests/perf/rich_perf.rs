use crate::common::*;
use iron_sheets::command::Command;
use iron_sheets::preview::markdown::rich::{Rich, Sink};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[test]
fn copying_a_long_note_with_pictures_leaves_the_frame_free() {
    let fx = Fx::new();
    for i in 0..10u32 {
        let mut n = i + 1;
        let photo = image::RgbImage::from_fn(3000, 2000, |x, y| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let grain = (n >> 28) as f32;
            let (x, y) = (x as f32 / 90.0 + i as f32, y as f32 / 70.0);
            let wave = |k: f32| (110.0 + 60.0 * (x * k).sin() + 60.0 * (y / k).cos() + grain) as u8;
            image::Rgb([wave(1.0), wave(1.7), wave(0.6)])
        });
        let ext = if i % 2 == 0 { "jpg" } else { "png" };
        photo
            .save(fx.notes().join(format!("p{i}.{ext}")))
            .expect("photo");
    }
    let mut text = String::new();
    for i in 0..4000 {
        let math = if i % 20 == 0 {
            format!("$x^{i}$")
        } else {
            "words".into()
        };
        text += &format!(
            "## Part {i}\n\nSome **bold** text with {math} and [a link](https://example.org/{i}).\n\n- one\n- two\n\n"
        );
        if i % 400 == 0 {
            text += &format!(
                "![pic](p{}.{})\n\n",
                i / 400,
                if i % 800 == 0 { "jpg" } else { "png" }
            );
        }
    }
    let p = fx.notes().join("Long.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    wait_background_idle(&mut h);
    let got: Arc<Mutex<Vec<Rich>>> = Arc::default();
    let sink = got.clone();
    h.state_mut().app().state.ui.md_preview.rich.sink = Some(Sink {
        room: || 11 << 20,
        upgrade: Arc::new(move |r, _| {
            sink.lock().expect("lock").push(r);
            Ok(true)
        }),
    });
    let time = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let t = Instant::now();
        h.step();
        t.elapsed().as_secs_f64() * 1000.0
    };
    let idle = (0..20).map(|_| time(&mut h)).fold(0.0, f64::max);
    h.state_mut().app().state.commands.push(Command::CopyRich);
    let start = Instant::now();
    let first = time(&mut h);
    let mut worst: f64 = 0.0;
    while h.state_mut().app().state.ui.md_preview.rich.busy() && start.elapsed().as_secs() < 60 {
        worst = worst.max(time(&mut h));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let all = start.elapsed().as_secs_f64() * 1000.0;
    let got = got.lock().expect("lock");
    let r = got.first().expect("copied");
    eprintln!(
        "rich copy of {} KB, 200 formulas, 10 pictures: copy frame {first:.2} ms, worst later frame {worst:.2} ms (idle worst {idle:.2} ms), done after {all:.0} ms, html {} KB, {} pictures, {} left out",
        text.len() / 1024,
        r.html.len() / 1024,
        r.html.matches("data:image/").count(),
        r.left_out
    );
    assert!(
        first < 16.0 + idle,
        "the copy itself runs off the UI thread"
    );
}
