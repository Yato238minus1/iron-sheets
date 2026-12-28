use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

fn prev(h: &mut H) -> &mut iron_sheets::preview::markdown::MarkdownPreview {
    &mut h.state_mut().app().state.ui.md_preview
}

fn click(h: &mut H, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
}

fn open_note(fx: &Fx, text: &str, mode: ViewMode) -> H {
    let p = fx.notes().join("Host.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(mode));
    settle(&mut h);
    h
}

fn wait(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in wait_frames() {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timeout: {what}");
}

fn image_rect(h: &mut H) -> Option<egui::Rect> {
    prev(h)
        .hits
        .iter()
        .find(|(_, l)| l == "image")
        .map(|(r, _)| *r)
}

fn hit(h: &mut H, label: &str) -> Option<egui::Rect> {
    prev(h)
        .hits
        .iter()
        .find(|(_, l)| l == label)
        .map(|(r, _)| *r)
}

fn press_button(h: &mut H, r: egui::Rect, label: &str) {
    h.event(Event::PointerMoved(r.center()));
    h.step();
    wait(h, label, |h| hit(h, label).is_some());
    let b = hit(h, label).expect(label);
    click(h, b.center());
}

#[test]
fn image_buttons_open_fullscreen_and_window_and_a_plain_click_opens_nothing() {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let mut h = open_note(&fx, "# T\n\n![[pic.png]]\n", ViewMode::Preview);
    wait(&mut h, "image painted", |h| image_rect(h).is_some());
    let r = image_rect(&mut h).expect("rect");
    click(&mut h, r.center());
    assert!(
        prev(&mut h).image_full.is_none() && prev(&mut h).image_win.is_none(),
        "plain click opens nothing"
    );
    assert!(
        hit(&mut h, "view-window").is_some() && hit(&mut h, "view-fullscreen").is_some(),
        "buttons on hover"
    );
    shot(&mut h, "images-buttons");
    press_button(&mut h, r, "view-fullscreen");
    assert!(
        prev(&mut h).image_full.is_some() && prev(&mut h).image_win.is_none(),
        "fullscreen opened"
    );
    h.step();
    shot(&mut h, "images-fullscreen");
    h.key_press(egui::Key::Escape);
    h.step();
    h.step();
    assert!(prev(&mut h).image_full.is_none(), "Esc closes fullscreen");
    press_button(&mut h, r, "view-window");
    assert!(
        prev(&mut h).image_win.is_some() && prev(&mut h).image_full.is_none(),
        "window opened"
    );
    let c = h.ctx.content_rect().center();
    h.event(Event::PointerMoved(c));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 200.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    for _ in 0..12 {
        h.step();
    }
    let z = prev(&mut h)
        .image_win
        .as_ref()
        .map(|v| v.lock().item.view.zoom)
        .expect("open");
    assert!(z > 1.05, "zoomed: {z}");
    shot(&mut h, "images-window-zoomed");
    click(&mut h, c);
    click(&mut h, c);
    assert!(
        prev(&mut h)
            .image_win
            .as_ref()
            .is_some_and(|v| (v.lock().item.view.zoom - 1.0).abs() < 1e-4),
        "reset by double-click"
    );
    h.key_press(egui::Key::Escape);
    h.step();
    h.step();
    assert!(prev(&mut h).image_win.is_none(), "Esc closes");
}

#[test]
fn pasting_an_image_writes_the_file_inserts_the_embed_and_shows_in_the_preview() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let fx = Fx::new();
    let note = fx.notes().join("Host.md");
    std::fs::write(&note, "# T\n\nbefore\n").expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(std::time::Duration::from_secs(10));
    h.get_all_by_label("Host.md")
        .next()
        .expect("in tree")
        .click();
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    let img = egui::ColorImage::filled([8, 6], egui::Color32::from_rgb(200, 40, 40));
    h.event(Event::PasteImage(std::sync::Arc::new(img)));
    wait(&mut h, "embed inserted", |h| {
        h.state_mut()
            .app()
            .state
            .docs
            .get(&note)
            .is_some_and(|d| d.text.contains("![[Pasted image "))
    });
    let text = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&note)
        .expect("doc")
        .text
        .clone();
    let name = text
        .split("![[")
        .nth(1)
        .and_then(|s| s.split("]]").next())
        .expect("name")
        .to_string();
    assert!(
        fx.notes().join("assets").join(&name).is_file(),
        "written to <note dir>/assets: {name}"
    );
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    wait(&mut h, "pasted image resolves in the preview", |h| {
        prev(h).hits.iter().any(|(_, l)| l == "slot")
    });
    wait_background_idle(&mut h);
    shot(&mut h, "images-pasted");
    let r = prev(&mut h)
        .hits
        .iter()
        .find(|(_, l)| l == "slot")
        .map(|(r, _)| *r)
        .expect("slot");
    click(&mut h, r.center());
    assert!(prev(&mut h).image_win.is_none() && prev(&mut h).image_full.is_none());
    press_button(&mut h, r, "view-window");
    assert!(prev(&mut h).image_win.is_some());
}

#[test]
fn pasting_into_an_untitled_note_waits_for_saving() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::StartUntitled {
            text: String::new(),
        });
    settle(&mut h);
    h.get_by_role(Role::MultilineTextInput).click();
    settle(&mut h);
    h.event(Event::PasteImage(std::sync::Arc::new(
        egui::ColorImage::filled([2, 2], egui::Color32::RED),
    )));
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert!(
        st.notice
            .as_ref()
            .is_some_and(|n| n.text.contains("Save the note first"))
    );
    assert!(!fx.notes().join("assets").exists() && !fx.home().join("assets").exists());
}

#[test]
fn inline_image_buttons_work_in_a_paragraph_with_a_link() {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let mut h = open_note(
        &fx,
        "# T\n\nSee [[Ideas]] and ![[pic.png]] here.\n",
        ViewMode::Preview,
    );
    wait(&mut h, "inline image painted", |h| hit(h, "slot").is_some());
    let r = hit(&mut h, "slot").expect("slot");
    h.event(Event::PointerMoved(egui::pos2(r.center().x, r.max.y - 2.0)));
    h.step();
    h.step();
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::Default,
        "arrow over the image"
    );
    h.event(Event::PointerMoved(egui::pos2(
        r.max.x + 20.0,
        r.center().y,
    )));
    h.step();
    h.step();
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::Text,
        "caret over the text"
    );
    press_button(&mut h, r, "view-fullscreen");
    assert!(
        prev(&mut h).image_full.is_some(),
        "the button wins over the paragraph's link area"
    );
}

#[test]
fn an_inline_image_leaves_no_empty_band_below_it_and_no_caret_beside_short_rows() {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let mut h = open_note(&fx, "- item\n![[pic.png]]\n\nafter\n", ViewMode::Preview);
    wait(&mut h, "inline image painted", |h| hit(h, "slot").is_some());
    let img = hit(&mut h, "slot").expect("slot");
    let next = prev(&mut h)
        .block_rects
        .iter()
        .find(|(i, _)| *i == 1)
        .map(|(_, r)| *r)
        .expect("next block");
    shot(&mut h, "images-inline-in-list");
    let gap = next.min.y - img.max.y;
    assert!(
        gap < img.height() / 3.0,
        "empty band below the image: {gap} (image {img:?}, next block {next:?})"
    );
    h.event(Event::PointerMoved(egui::pos2(
        next.max.x - 10.0,
        next.center().y,
    )));
    h.step();
    h.step();
    assert_ne!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::Text,
        "no caret beside a short row"
    );
    h.event(Event::PointerMoved(egui::pos2(
        next.min.x + 8.0,
        next.center().y,
    )));
    h.step();
    h.step();
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::Text,
        "caret over the text"
    );
}

#[test]
fn a_linked_inline_image_has_no_view_buttons() {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let mut h = open_note(
        &fx,
        "# T\n\nSee [![x](pic.png)](Ideas.md) here.\n",
        ViewMode::Preview,
    );
    wait(&mut h, "inline image painted", |h| hit(h, "slot").is_some());
    let r = hit(&mut h, "slot").expect("slot");
    h.event(Event::PointerMoved(r.center()));
    h.step();
    h.step();
    assert!(
        hit(&mut h, "view-window").is_none(),
        "the link owns the click"
    );
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
}

#[test]
fn the_worker_sizes_an_image_and_its_block_jumps_at_most_once() {
    let fx = Fx::new();
    image::RgbaImage::from_pixel(300, 120, image::Rgba([200, 80, 40, 255]))
        .save(fx.notes().join("wide.png"))
        .expect("png");
    let p = fx.notes().join("Host.md");
    std::fs::write(&p, "# T\n\n![[wide.png]]\n\nafter\n").expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let mut heights: Vec<f32> = Vec::new();
    for _ in wait_frames() {
        h.step();
        let b = prev(&mut h)
            .block_rects
            .iter()
            .find(|(i, _)| *i == 1)
            .map(|(_, r)| r.height());
        if let Some(b) = b.filter(|b| heights.last() != Some(b)) {
            heights.push(b);
        }
        if image_rect(&mut h).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let r = image_rect(&mut h).expect("image painted");
    assert_eq!((r.width(), r.height()), (300.0, 120.0), "{r:?}");
    assert!(
        heights.len() <= 2,
        "the block jumped more than once: {heights:?}"
    );
    shot(&mut h, "preview_image_worker");
}

#[test]
fn image_preview_error_retry_and_inflight_counter() {
    use egui_kittest::kittest::Queryable;
    let fx = Fx::new();
    let bad = fx.notes().join("bad.png");
    std::fs::write(&bad, b"not a valid png").expect("write bad png");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: bad.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    wait(&mut h, "image error shown", |h| {
        h.query_by_label("Retry").is_some()
    });
    settle(&mut h);
    assert!(h.query_by_label_contains("Cannot show image:").is_some());
    shot(&mut h, "images-preview-error");

    std::fs::copy(fx.journal().join("picture.png"), &bad).expect("copy valid png");
    h.get_by_label("Retry").click();
    wait(&mut h, "retry succeeded", |h| {
        h.query_by_label("Retry").is_none()
    });
    settle(&mut h);
    shot(&mut h, "images-preview-retried");
    {
        let st = &mut h.state_mut().app().state;
        iron_sheets::perf::collect_inflight(st);
        assert_eq!(st.ui.image_preview.in_flight(), 0);
        assert!(
            st.perf
                .inflight
                .iter()
                .any(|(k, v)| *k == "image/mermaid decodes" && *v == 0)
        );
    }
    wait_background_idle(&mut h);
}

#[test]
fn two_image_tabs_in_two_leaves_each_load_once() {
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    for name in ["a.png", "b.png"] {
        let p = fx.notes().join(name);
        std::fs::copy(fx.journal().join("picture.png"), &p).expect("copy png");
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
    }
    let first = h.state_mut().app().state.tabs.tabs[0].id;
    split_off(&mut h.state_mut().app().state, first);
    settle(&mut h);
    assert_eq!(h.state_mut().app().state.ui.dock.leaves(), 2);
    wait(&mut h, "both images decoded", |h| {
        h.state_mut().app().state.ui.image_preview.in_flight() == 0
    });
    for _ in 0..6 {
        h.step();
        assert_eq!(
            h.state_mut().app().state.ui.image_preview.in_flight(),
            0,
            "a leaf restarted the other leaf's decode"
        );
    }
    shot(&mut h, "image_two_leaves");
}

#[test]
fn two_leaves_on_one_image_share_one_decode() {
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let img = fx.notes().join("same.png");
    std::fs::copy(fx.journal().join("picture.png"), &img).expect("copy png");
    std::fs::write(fx.notes().join("Other.md"), "Other\n").expect("write");
    for p in [img.clone(), fx.notes().join("Other.md")] {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
    }
    let first = h.state_mut().app().state.tabs.tabs[0].id;
    h.state_mut().app().state.tabs.tabs[1].path = img;
    split_off(&mut h.state_mut().app().state, first);
    settle(&mut h);
    assert_eq!(h.state_mut().app().state.ui.dock.leaves(), 2);
    let sizes = |h: &mut H| h.state_mut().app().state.ui.image_preview.texture_sizes();
    wait(&mut h, "image decoded", |h| {
        h.state_mut().app().state.ui.image_preview.in_flight() == 0 && !sizes(h).is_empty()
    });
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(sizes(&mut h).len(), 1, "one texture for both leaves");
    shot(&mut h, "image_two_leaves_one_note");
}

#[test]
fn going_back_to_an_image_tab_shows_it_at_once_and_closing_it_frees_it() {
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes(), fx.journal()]), 0.05);
    let img = fx.journal().join("picture.png");
    for p in [img.clone(), fx.notes().join("Ideas.md")] {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
        wait(&mut h, "image decoded", |h| {
            h.state_mut()
                .app()
                .state
                .ui
                .image_preview
                .size_of(&img)
                .is_some()
        });
    }
    let st = &mut h.state_mut().app().state;
    let i = st
        .tabs
        .tabs
        .iter()
        .position(|t| t.path == img)
        .expect("tab");
    st.commands.push(Command::ActivateTab(i));
    h.step();
    let st = &mut h.state_mut().app().state;
    assert_eq!(st.tabs.active_path(), Some(img.as_path()));
    assert_eq!(st.ui.image_preview.in_flight(), 0, "no new decoding");
    assert_eq!(st.ui.image_preview.size_of(&img), Some([64, 48]));
    st.commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert_ne!(st.tabs.active_path(), Some(img.as_path()));
    st.commands.push(Command::HistoryBack);
    for _ in 0..3 {
        h.step();
        let st = &h.state_mut().app().state;
        assert_eq!(st.tabs.active_path(), Some(img.as_path()));
        assert_eq!(st.ui.image_preview.in_flight(), 0, "back in the same tab");
        assert_eq!(st.ui.image_preview.size_of(&img), Some([64, 48]));
    }
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::CloseTab(i));
    h.step();
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .image_preview
            .texture_sizes()
            .is_empty(),
        "a closed tab keeps no picture"
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    image::RgbaImage::new(24, 16).save(&img).expect("png");
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::ReopenClosedTab);
    wait(&mut h, "the new picture", |h| {
        let st = &h.state_mut().app().state;
        let size = st.ui.image_preview.size_of(&img);
        assert_ne!(size, Some([64, 48]), "no stale picture");
        st.tabs.active_path() == Some(img.as_path()) && size == Some([24, 16])
    });
}

#[test]
fn an_image_changed_on_disk_is_decoded_again() {
    let fx = Fx::new();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let img = fx.notes().join("changing.png");
    image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 30, 30, 255]))
        .save(&img)
        .expect("png");
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: img.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    let sizes = |h: &mut H| h.state_mut().app().state.ui.image_preview.texture_sizes();
    wait(&mut h, "first decode", |h| sizes(h) == vec![[40, 30]]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    image::RgbaImage::from_pixel(24, 16, image::Rgba([30, 200, 30, 255]))
        .save(&img)
        .expect("png");
    let _ = h.state_mut().app().state.docs.reload(&img);
    wait(&mut h, "decoded again", |h| {
        assert!(!sizes(h).is_empty(), "the old picture stays until then");
        sizes(h) == vec![[24, 16]]
    });

    let mut whole = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(50, 20, image::Rgba([30, 30, 200, 255]))
        .write_to(&mut whole, image::ImageFormat::Png)
        .expect("png");
    let whole = whole.into_inner();
    let failed = |h: &H| h.query_by_label_contains("Cannot show image").is_some();
    let write = |h: &mut H, bytes: &[u8]| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&img, bytes).expect("write");
        let _ = h.state_mut().app().state.docs.reload(&img);
        h.step();
    };
    write(&mut h, &whole[..whole.len() / 2]);
    wait(&mut h, "half a picture is read", |h| {
        h.state_mut().app().state.ui.image_preview.in_flight() == 0
    });
    h.step();
    assert!(!failed(&h), "half a picture gets a second try");
    std::fs::write(&img, &whole).expect("write");
    wait(&mut h, "the second try", |h| {
        assert!(!failed(h));
        sizes(h) == vec![[50, 20]]
    });

    write(&mut h, b"broken");
    wait(&mut h, "a lasting error is told", |h| failed(h));
    let size = h.state_mut().app().state.ui.image_preview.size_of(&img);
    assert_eq!(size, None, "no size of a picture that is gone");
}

#[test]
fn an_image_wider_than_the_texture_side_is_drawn_whole_in_tiles() {
    let fx = Fx::new();
    let p = fx.notes().join("wide.png");
    image::RgbaImage::from_fn(5000, 300, |x, y| {
        let c = (x * 255 / 5000) as u8;
        match x {
            4900.. => image::Rgba([220, 30, 30, 255]),
            _ if y < 30 => image::Rgba([30, 30, 220, 255]),
            _ => image::Rgba([c, 160, 255 - c, 255]),
        }
    })
    .save(&p)
    .expect("png");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    let sizes = |h: &mut H| h.state_mut().app().state.ui.image_preview.texture_sizes();
    wait(&mut h, "tiles uploaded", |h| !sizes(h).is_empty());
    settle(&mut h);
    let side = h.ctx.input(|i| i.max_texture_side);
    let got = sizes(&mut h);
    assert!(
        side < 5000,
        "the test needs a cap below the width, got {side}"
    );
    assert_eq!(got.len(), 5000usize.div_ceil(side), "{got:?}");
    assert!(got.iter().all(|s| s[0] <= side && s[1] == 300), "{got:?}");
    assert_eq!(got.iter().map(|s| s[0]).sum::<usize>(), 5000);
    shot(&mut h, "images-wide-file-tiled");
    h.step();
    assert_eq!(h.output().textures_delta.set.len(), 0, "idle frame uploads");
    wait_background_idle(&mut h);
}

fn wide_png(fx: &Fx) {
    let mut img = image::RgbaImage::new(400, 200);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgba([(x / 2) as u8, (y + 40) as u8, 160, 255]);
    }
    img.save(fx.notes().join("wide.png")).expect("png");
}

fn text_of(h: &mut H, fx: &Fx) -> String {
    let p = fx.notes().join("Host.md");
    h.state_mut()
        .app()
        .state
        .docs
        .get(&p)
        .expect("doc")
        .text
        .clone()
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn resize_handle(h: &mut H) -> egui::Rect {
    use egui_kittest::kittest::Queryable;
    h.get_by_label("Resize image").rect()
}

#[test]
fn dragging_the_resize_handle_rewrites_the_size_in_one_undo_step() {
    for mode in [ViewMode::Live, ViewMode::Preview] {
        for (src, want) in [
            ("![[wide.png|200]]", "![[wide.png|260]]"),
            ("![[wide.png]]", "![[wide.png|260]]"),
            ("![a cat|200x100](wide.png)", "![a cat|260x130](wide.png)"),
        ] {
            let fx = Fx::new();
            wide_png(&fx);
            let note = format!("# T\n\nabove\n\n{src}\n\nbelow\n");
            let mut h = open_note(&fx, &note, mode);
            wait(&mut h, "image texture", |h| {
                h.state_mut().app().state.ui.editor.live_painted > 0 || image_rect(h).is_some()
            });
            let start = resize_handle(&mut h).center();
            let before = if src.contains("200") { 200.0 } else { 400.0 };
            drag(&mut h, start, start + egui::vec2(260.0 - before, 0.0));
            settle(&mut h);
            shot(&mut h, &format!("image-resize-{mode:?}"));
            let text = text_of(&mut h, &fx);
            assert!(text.contains(want), "{mode:?} {src}: {text}");
            h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Z);
            settle(&mut h);
            if mode == ViewMode::Live {
                assert_eq!(text_of(&mut h, &fx), note, "one undo restores {src}");
            }
        }
    }
}

#[test]
fn image_sizes_apply_in_preview_and_live() {
    let fx = Fx::new();
    wide_png(&fx);
    let note = "# T\n\n![[wide.png|120]]\n\n![b|150x50](wide.png)\n\n<img src=\"wide.png\" width=\"90\">\n\ntext ![|60](wide.png) inline\n";
    let mut h = open_note(&fx, note, ViewMode::Preview);
    wait(&mut h, "images", |h| {
        prev(h)
            .hits
            .iter()
            .filter(|(_, l)| l == "image" || l == "slot")
            .count()
            >= 4
    });
    settle(&mut h);
    shot(&mut h, "image-sizes-preview");
    let mut ws: Vec<(f32, f32)> = prev(&mut h)
        .hits
        .iter()
        .filter(|(_, l)| l == "image" || l == "slot")
        .map(|(r, _)| (r.width().round(), r.height().round()))
        .collect();
    ws.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(
        ws,
        [(60.0, 30.0), (90.0, 45.0), (120.0, 60.0), (150.0, 50.0)],
        "{ws:?}"
    );
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    settle(&mut h);
    wait(&mut h, "live images", |h| {
        h.state_mut().app().state.ui.editor.live_painted >= 2
    });
    shot(&mut h, "image-sizes-live");
}

#[test]
fn a_big_image_shown_small_is_decoded_at_its_shown_size() {
    let fx = Fx::new();
    let mut img = image::RgbaImage::new(1600, 800);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]);
    }
    img.save(fx.notes().join("big.png")).expect("png");
    let mut h = open_note(&fx, "# T\n\n![[big.png|200]]\n", ViewMode::Preview);
    wait(&mut h, "image", |h| image_rect(h).is_some());
    let p = fx.notes().join("big.png");
    let tex = prev(&mut h).texture_size(&p).expect("texture");
    assert!(
        tex[0] <= 256 && tex[0] >= 200,
        "texture {tex:?} for 200 pt at 1 ppp"
    );
    let r = image_rect(&mut h).expect("rect");
    press_button(&mut h, r, "view-fullscreen");
    wait(&mut h, "full decode", |h| {
        prev(h).texture_size(&p).is_some_and(|t| t[0] >= 1600)
    });
}

#[test]
fn preview_resize_works_in_quotes_lists_and_img_tags_and_keeps_the_caret() {
    for (src, want) in [
        ("> ![a|200](wide.png)", "> ![a|260](wide.png)"),
        ("- ![a](wide.png)", "- ![a|260](wide.png)"),
        (
            "<img src=\"wide.png\" width=\"200\" height=\"100\">",
            "<img src=\"wide.png\" width=\"260\" height=\"130\">",
        ),
    ] {
        let fx = Fx::new();
        wide_png(&fx);
        let note = format!("# T\n\nabove\n\n{src}\n\nbelow\n");
        let mut h = open_note(&fx, &note, ViewMode::Split);
        let caret = note.find("below").expect("below") + 2;
        h.state_mut()
            .app()
            .state
            .tabs
            .active_tab_mut()
            .expect("tab")
            .pending_cursor = Some(caret..caret);
        wait(&mut h, "image texture", |h| image_rect(h).is_some());
        settle(&mut h);
        let r = image_rect(&mut h).expect("image");
        let before = r.width();
        let start = r.right_bottom() - egui::vec2(4.0, 4.0);
        drag(&mut h, start, start + egui::vec2(260.0 - before, 0.0));
        settle(&mut h);
        let text = text_of(&mut h, &fx);
        assert!(text.contains(want), "{src}: {text}");
        let cur = h
            .state_mut()
            .app()
            .state
            .tabs
            .active_tab()
            .and_then(|t| t.cursor.clone());
        let kept = text.find("below").expect("below") + 2;
        assert_eq!(
            cur,
            Some(kept..kept),
            "{src}: the editor caret stays in 'below'"
        );
    }
}
