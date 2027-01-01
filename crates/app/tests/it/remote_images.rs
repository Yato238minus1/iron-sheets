use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_app_core::dialogs::Dialog;
use iron_sheets_app_core::remote_images::RemoteImage;
use iron_sheets_core::config::ViewMode;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

struct Server {
    base: String,
    hits: Arc<AtomicUsize>,
}

fn serve(w: u32, h: u32) -> Server {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([40, 160, 90, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("png");
    let png = png.into_inner();
    let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", l.local_addr().expect("addr"));
    let hits = Arc::new(AtomicUsize::new(0));
    let n = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut buf = [0u8; 4096];
            let k = s.read(&mut buf).unwrap_or(0);
            let first = n.fetch_add(1, Ordering::SeqCst) == 0;
            let flaky = String::from_utf8_lossy(&buf[..k]).contains("/flaky");
            let (status, body) = match flaky && first {
                true => ("503 Busy", &[][..]),
                false => ("200 OK", &png[..]),
            };
            let len = body.len();
            let head =
                format!("HTTP/1.1 {status}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
        }
    });
    Server { base, hits }
}

fn wait(h: &mut H, what: &str, mut cond: impl FnMut(&mut H) -> bool) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(12) {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    shot(h, "remote-image-timeout");
    panic!("timed out waiting for: {what}");
}

fn open(fx: &Fx, text: &str, view: ViewMode, trusted: bool) -> (H, PathBuf) {
    let p = fx.notes().join("Remote.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    if trusted {
        st(&mut h).config.trusted_folders = vec![fx.notes().to_string_lossy().into_owned()];
    }
    st(&mut h).commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(view));
    (h, p)
}

fn st(h: &mut H) -> &mut iron_sheets::state::AppState {
    &mut h.state_mut().app().state
}

fn ready(h: &mut H, url: &str) -> bool {
    matches!(st(h).remote_images.get(url), Some(RemoteImage::Ready(_)))
}

fn image_shown(h: &mut H, url: &str) -> bool {
    let Some(RemoteImage::Ready(p)) = st(h).remote_images.get(url) else {
        return false;
    };
    st(h)
        .ui
        .md_preview
        .images_mut()
        .texture(Path::new(&p))
        .is_some()
}

fn hit(h: &mut H, what: &str) -> Option<egui::Rect> {
    let hits = &st(h).ui.md_preview.hits;
    hits.iter().find(|(_, k)| k == what).map(|(r, _)| *r)
}

fn choose(h: &mut H, name: &str) {
    wait(h, "question", |h| st(h).dialogs.current.is_some());
    settle(h);
    h.get_by_label(name).click();
    wait(h, "answer", |h| st(h).dialogs.current.is_none());
}

#[test]
fn a_remote_image_loads_after_the_user_agrees_and_only_then() {
    let s = serve(200, 100);
    let fx = Fx::new();
    let url = format!("{}/pic.png", s.base);
    let (mut h, p) = open(
        &fx,
        &format!("# Remote\n\n![photo|300x150]({url})\n\nend\n"),
        ViewMode::Preview,
        false,
    );
    wait(&mut h, "placeholder", |h| hit(h, "remote-image").is_some());
    for _ in 0..20 {
        h.step();
    }
    let r = hit(&mut h, "remote-image").expect("painted");
    assert!(
        (r.width() - 300.0).abs() < 1.0 && (r.height() - 150.0).abs() < 1.0,
        "final geometry: {r:?}"
    );
    shot(&mut h, "remote-image-placeholder");
    h.get_by_label("Load").click();
    wait(&mut h, "question", |h| st(h).dialogs.current.is_some());
    settle(&mut h);
    shot(&mut h, "remote-image-confirm");
    h.get_by_label("Cancel").click();
    wait(&mut h, "closed", |h| st(h).dialogs.current.is_none());
    settle(&mut h);
    assert_eq!(s.hits.load(Ordering::SeqCst), 0, "nothing fetched yet");

    h.get_by_label("Load").click();
    choose(&mut h, "Trust this workspace and load");
    wait(&mut h, "image", |h| image_shown(h, &url));
    settle(&mut h);
    shot(&mut h, "remote-image-loaded");
    assert_eq!(s.hits.load(Ordering::SeqCst), 1);
    assert!(st(&mut h).config.remote_trusted(&fx.dirs(), &p));
    assert!(!st(&mut h).config_global.trust_remote);
}

#[test]
fn trusted_images_load_by_themselves_once_they_are_visible() {
    let s = serve(40, 20);
    let fx = Fx::new();
    let near = format!("{}/near.png", s.base);
    let cell = format!("{}/cell.png", s.base);
    let far = format!("{}/far.png", s.base);
    let filler = "line\n\n".repeat(200);
    let text = format!(
        "![][pic]\n\n| a | b |\n|---|---|\n| ![c]({cell}) | x |\n\n{filler}![]({far})\n\n[pic]: {near}\n"
    );
    let (mut h, _) = open(&fx, &text, ViewMode::Preview, true);
    wait(&mut h, "visible images", |h| {
        image_shown(h, &near) && image_shown(h, &cell)
    });
    for _ in 0..20 {
        h.step();
    }
    assert_eq!(st(&mut h).remote_images.get(&far), None, "not scrolled to");
    assert_eq!(s.hits.load(Ordering::SeqCst), 2);
    assert!(st(&mut h).dialogs.current.is_none());
}

#[test]
fn a_linked_remote_image_asks_first_and_then_is_the_link() {
    let s = serve(60, 30);
    let fx = Fx::new();
    let url = format!("{}/badge.png", s.base);
    let text = format!("[![build]({url})](Welcome.md) and text\n");
    let (mut h, _) = open(&fx, &text, ViewMode::Preview, false);
    let tip = format!("link:{url}");
    wait(&mut h, "chip", |h| hit(h, &tip).is_some());
    settle(&mut h);
    shot(&mut h, "remote-image-inline");
    let at = hit(&mut h, &tip).expect("chip").center();
    click_at(&mut h, at);
    choose(&mut h, "Load");
    wait(&mut h, "image", |h| image_shown(h, &url));
    settle(&mut h);
    shot(&mut h, "remote-image-inline-loaded");
    assert!(hit(&mut h, &tip).is_none(), "the outer link is left");
    let at = hit(&mut h, "link:Welcome.md").expect("outer link").center();
    click_at(&mut h, at);
    wait(&mut h, "linked note", |h| {
        st(h)
            .tabs
            .active_tab()
            .is_some_and(|t| t.path.ends_with("Welcome.md"))
    });
}

fn click_at(h: &mut H, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    }
}

#[test]
fn live_shows_the_placeholder_a_failure_with_retry_and_the_image() {
    let s = serve(200, 100);
    let fx = Fx::new();
    let url = format!("{}/flaky.png", s.base);
    let text = format!("Start\n\n![photo]({url})\n\nEnd\n");
    let (mut h, _) = open(&fx, &text, ViewMode::Live, false);
    wait(&mut h, "placeholder", |h| {
        h.query_by_label("Load").is_some()
    });
    settle(&mut h);
    shot(&mut h, "remote-image-live");
    h.get_by_label("Load").click();
    wait(&mut h, "question", |h| {
        matches!(st(h).dialogs.current, Some(Dialog::Confirm { .. }))
    });
    settle(&mut h);
    let Some(Dialog::Confirm { on_ok, .. }) = st(&mut h).dialogs.current.take() else {
        panic!("question");
    };
    st(&mut h).commands.extend(on_ok);
    wait(&mut h, "failure", |h| h.query_by_label("Retry").is_some());
    settle(&mut h);
    shot(&mut h, "remote-image-live-failed");
    h.get_by_label("Retry").click();
    wait(&mut h, "image", |h| image_shown(h, &url));
    settle(&mut h);
    shot(&mut h, "remote-image-live-loaded");
    assert!(ready(&mut h, &url));
    assert_eq!(s.hits.load(Ordering::SeqCst), 2);
}

fn popup_hit(h: &mut H, level: usize, what: &str) -> Option<egui::Rect> {
    let mut popup = &st(h).ui.page_popup;
    for _ in 0..level {
        popup = popup.child()?;
    }
    let hits = &popup.preview_rect().0.hits;
    hits.iter().find(|(_, k)| k == what).map(|(r, _)| *r)
}

#[test]
fn an_image_loads_inside_the_hover_popup() {
    let s = serve(200, 100);
    let fx = Fx::new();
    let url = format!("{}/pic.png", s.base);
    std::fs::write(fx.notes().join("Pics.md"), format!("![photo]({url})\n")).expect("write");
    std::fs::write(fx.notes().join("Outer.md"), "Then [[Pics]]\n").expect("write");
    let (mut h, _) = open(&fx, "See [[Outer]] here\n", ViewMode::Preview, false);
    st(&mut h).config.page_preview = iron_sheets_core::config::PagePreview::Always;
    wait(&mut h, "link", |h| hit(h, "link:Outer").is_some());
    settle(&mut h);
    let at = hit(&mut h, "link:Outer").expect("link").center();
    h.hover_at(at);
    wait(&mut h, "popup", |h| popup_hit(h, 0, "link:Pics").is_some());
    let at = popup_hit(&mut h, 0, "link:Pics").expect("link").center();
    h.hover_at(at);
    wait(&mut h, "popup in the popup", |h| {
        popup_hit(h, 1, "remote-image").is_some()
    });
    wait(&mut h, "button", |h| h.query_by_label("Load").is_some());
    settle(&mut h);
    shot(&mut h, "remote-image-popup-placeholder");
    let button = h.get_by_label("Load").rect().center();
    click_at(&mut h, button);
    wait(&mut h, "question", |h| st(h).dialogs.current.is_some());
    settle(&mut h);
    let Some(Dialog::Confirm { on_ok, .. }) = st(&mut h).dialogs.current.take() else {
        panic!("question");
    };
    st(&mut h).commands.extend(on_ok);
    wait(&mut h, "image in the popup", |h| {
        ready(h, &url) && popup_hit(h, 1, "remote-image").is_none()
    });
    settle(&mut h);
    let popup = &st(&mut h).ui.page_popup;
    assert!(
        popup
            .child()
            .is_some_and(iron_sheets::preview::popup::PagePopup::is_open)
    );
    shot(&mut h, "remote-image-popup");
    assert_eq!(s.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn the_folder_of_an_embedded_note_decides_its_trust() {
    let s = serve(40, 20);
    let fx = Fx::new();
    let web = fx.notes().join("web");
    std::fs::create_dir_all(&web).expect("mkdir");
    let mine = format!("{}/mine.png", s.base);
    let other = format!("{}/other.png", s.base);
    std::fs::write(web.join("Inside.md"), format!("![]({mine})\n")).expect("write");
    std::fs::write(fx.notes().join("Outside.md"), format!("![]({other})\n")).expect("write");
    let text = "![[Inside]]\n\n![[Outside]]\n";
    let (mut h, _) = open(&fx, text, ViewMode::Preview, false);
    st(&mut h).config.trusted_folders = vec![web.to_string_lossy().into_owned()];
    wait(&mut h, "trusted embed", |h| ready(h, &mine));
    wait(&mut h, "placeholder", |h| {
        h.query_by_label("Load").is_some()
    });
    for _ in 0..20 {
        h.step();
    }
    assert_eq!(st(&mut h).remote_images.get(&other), None);

    let host = web.join("Host.md");
    std::fs::write(&host, "![[Outside]]\n").expect("write");
    st(&mut h).commands.push(Command::OpenPath {
        path: host,
        new_tab: false,
        line: None,
    });
    wait(&mut h, "placeholder in a trusted host", |h| {
        h.query_by_label("Load").is_some()
    });
    for _ in 0..20 {
        h.step();
    }
    assert_eq!(st(&mut h).remote_images.get(&other), None);
    assert_eq!(s.hits.load(Ordering::SeqCst), 1);
}

#[cfg(feature = "d2")]
#[test]
fn a_web_picture_in_a_diagram_loads_from_the_preview_live_and_the_viewer() {
    let greens = |h: &mut H, view: &str| {
        let img = image::open(shot(h, &format!("d2-web-{view}"))).expect("png");
        let img = img.into_rgba8();
        let green = |p: &&image::Rgba<u8>| p.0[..3] == [40, 160, 90];
        img.pixels().filter(green).count()
    };
    for view in ["preview", "live", "viewer"] {
        let s = serve(64, 64);
        let fx = Fx::new();
        let text = format!(
            "Start\n\n```d2\na: Aaa {{icon: {}/logo.png}}\n```\n",
            s.base
        );
        let mode = match view {
            "live" => ViewMode::Live,
            _ => ViewMode::Preview,
        };
        let (mut h, _) = open(&fx, &text, mode, false);
        if view != "live" {
            wait(&mut h, "the line", |h| hit(h, "diagram-ask").is_some());
        }
        if view == "viewer" {
            let pic = hit(&mut h, "diagram").expect("a diagram");
            h.hover_at(pic.center());
            wait(&mut h, "a button", |h| hit(h, "view-fullscreen").is_some());
            let full = hit(&mut h, "view-fullscreen").expect("a button");
            click_at(&mut h, full.center());
        }
        if view == "preview" {
            let at = hit(&mut h, "diagram-ask").expect("a line");
            click_at(&mut h, at.left_center() + egui::vec2(8.0, 0.0));
        } else {
            let line = "logo.png (load from";
            wait(&mut h, "the line", |h| {
                h.query_all_by_label_contains(line).last().is_some()
            });
            settle(&mut h);
            assert_eq!(greens(&mut h, view), 0);
            let front = h.query_all_by_label_contains(line).last();
            front.expect("a line").click();
        }
        wait(&mut h, "question", |h| st(h).dialogs.current.is_some());
        settle(&mut h);
        shot(&mut h, &format!("d2-web-{view}-question"));
        choose(&mut h, "Load");
        wait(&mut h, "the picture", |h| greens(h, view) > 100);
        settle(&mut h);
        assert!(h.query_by_label_contains("logo.png").is_none(), "{view}");
    }
}

#[cfg(feature = "d2")]
#[test]
fn an_export_holds_the_web_pictures_of_the_preview_and_names_the_others() {
    let s = serve(64, 64);
    let fx = Fx::new();
    let url = format!("{}/logo.png", s.base);
    let text = format!("Start\n\n```d2\na: Aaa {{icon: {url}}}\n```\n");
    let (mut h, p) = open(&fx, &text, ViewMode::Preview, false);
    let greens = |p: &Path| {
        let img = image::open(p).expect("png").into_rgba8();
        let green = |p: &&image::Rgba<u8>| p.0[..3] == [40, 160, 90];
        img.pixels().filter(green).count()
    };
    let export = |h: &mut H, format: &str, file: &str| {
        if let Some(t) = st(h).tabs.active_tab_mut() {
            t.cursor = Some(20..20);
        }
        st(h).commands.push(Command::ExportD2);
        wait(h, "dialog", |h| h.query_by_label(format).is_some());
        settle(h);
        h.get_by_label(format).click();
        settle(h);
        h.get_by_label("Export...").click();
        let file = p.with_file_name(file);
        wait(h, "message", |h| {
            let said = |m: &str| m.contains("Exported") && m.contains(&*file.to_string_lossy());
            st(h).status.msgs.iter().any(|m| said(&m.text))
        });
        let last = st(h).status.msgs.iter().rev();
        let last = last
            .map(|m| m.text.clone())
            .find(|m| m.contains("Exported"));
        (file, last.unwrap_or_default())
    };
    wait(&mut h, "the line", |h| hit(h, "diagram-ask").is_some());
    let (png, said) = export(&mut h, "PNG", "Remote.png");
    assert_eq!(greens(&png), 0);
    assert!(said.contains(&url), "{said}");
    let (_, said) = export(&mut h, "SVG", "Remote.svg");
    assert!(said.contains(&url), "{said}");
    assert_eq!(s.hits.load(Ordering::SeqCst), 0, "nothing is fetched");

    let at = hit(&mut h, "diagram-ask").expect("a line");
    click_at(&mut h, at.left_center() + egui::vec2(8.0, 0.0));
    choose(&mut h, "Load");
    wait(&mut h, "the picture", |h| ready(h, &url));
    settle(&mut h);
    let (png, said) = export(&mut h, "PNG", "Remote 1.png");
    assert!(greens(&png) > 100);
    assert!(!said.contains(&url), "{said}");
    let (svg, said) = export(&mut h, "SVG", "Remote 1.svg");
    let svg = std::fs::read_to_string(svg).expect("svg");
    assert!(svg.contains("data:image/png;base64"), "{svg}");
    assert!(!svg.contains(&url) && !said.contains(&url), "{said}");
}

#[cfg(feature = "d2")]
#[test]
fn a_diagram_in_live_keeps_its_shape_while_its_pictures_are_missing() {
    let fx = Fx::new();
    let icon = |i| format!("a{i}: {{icon: http://127.0.0.1:9/{i}.png}}\n");
    let icons: String = (0..9).map(icon).collect();
    let row = (0..9).map(|i| format!("a{i}")).collect::<Vec<_>>();
    let row = row.join(" -> ");
    let text = format!("Start\n\n```d2\ndirection: right\n{icons}{row}\n```\n");
    let (mut h, _) = open(&fx, &text, ViewMode::Live, false);
    wait(&mut h, "the lines", |h| {
        h.query_all_by_label_contains("(load from").count() == 9
    });
    settle(&mut h);
    let textures = h.ctx.tex_manager();
    let textures = textures.read();
    let pictures = h.output().shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Mesh(m) if m.texture_id != Default::default() => Some(m),
        _ => None,
    });
    let widest = pictures.max_by_key(|m| m.calc_bounds().width() as u32);
    let widest = widest.expect("a diagram");
    let [w, h] = textures
        .meta(widest.texture_id)
        .expect("its size")
        .resolution;
    let ratio = widest.calc_bounds().aspect_ratio() * h as f32 / w as f32;
    assert!((ratio - 1.0).abs() < 0.02, "stretched by {ratio}");
}
