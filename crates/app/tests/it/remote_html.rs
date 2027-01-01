use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::md::BlockKind;
#[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
use iron_sheets_app_core::layout::{Area, DockOp};
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const LOAD: &str = if cfg!(feature = "webview") {
    "Load"
} else {
    "Open in browser"
};
const URL: &str = "https://www.youtube.com/embed/x";

fn wait(h: &mut H, what: &str, mut cond: impl FnMut(&mut H) -> bool) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(12) {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for: {what}");
}

fn opens_remote(c: &Command) -> bool {
    match c {
        Command::OpenUrl(_) | Command::LoadRemote { .. } => true,
        #[cfg(feature = "webview")]
        Command::OpenWeb { .. } | Command::ShowRemote { .. } => true,
        _ => false,
    }
}

fn open(h: &mut H, p: &Path, view: ViewMode) {
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
}

fn note(fx: &Fx) -> PathBuf {
    let dir = fx.notes().join("web");
    std::fs::create_dir_all(&dir).expect("dir");
    let p = dir.join("embeds.md");
    std::fs::write(
        &p,
        format!(
            "# Embeds\n\n<iframe width=\"560\" height=\"315\" src=\"{URL}\"></iframe>\n<p>Caption under the video</p>\n"
        ),
    )
    .expect("write");
    p
}

#[test]
fn remote_embeds_show_a_placeholder_and_load_nothing_until_clicked() {
    let fx = Fx::new();
    let p = note(&fx);
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    open(&mut h, &p, ViewMode::Preview);
    for _ in 0..40 {
        h.step();
        let st = &h.state_mut().app().state;
        assert!(
            !st.commands.iter().any(opens_remote),
            "opening the note must not load anything: {:?}",
            st.commands
        );
        #[cfg(feature = "webview")]
        assert!(st.tabs.tabs.iter().all(|t| t.web.is_none()));
    }
    wait(&mut h, "placeholder", |h| h.query_by_label(LOAD).is_some());
    settle(&mut h);
    let shown = &h.state_mut().app().state.ui.md_preview.hits;
    let r = shown
        .iter()
        .find(|(_, k)| k == "remote")
        .map(|(r, _)| *r)
        .expect("placeholder painted");
    assert!(
        (r.width() - 560.0).abs() < 1.0 && (r.height() - 315.0).abs() < 1.0,
        "final geometry from the iframe's size: {r:?}"
    );
    shot(&mut h, "remote-embed-placeholder");

    h.get_by_label(LOAD).click();
    wait(&mut h, "question", |h| {
        h.state_mut().app().state.dialogs.current.is_some()
    });
    settle(&mut h);
    shot(&mut h, "remote-embed-confirm");
    assert!(
        h.query_by_label_contains("Nothing from www.youtube.com")
            .is_some()
    );
}

#[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
fn painted(h: &mut H, kind: &str) -> usize {
    let hits = &h.state_mut().app().state.ui.md_preview.hits;
    hits.iter().filter(|(_, k)| k == kind).count()
}

#[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
#[test]
fn an_allowed_page_shows_in_its_place_in_the_note() {
    let fx = Fx::new();
    let p = note(&fx);
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.web.helper = Some(fx.notes().join("no-helper"));
    open(&mut h, &p, ViewMode::Preview);
    wait(&mut h, "placeholder", |h| h.query_by_label(LOAD).is_some());
    h.get_by_label(LOAD).click();
    wait(&mut h, "question", |h| {
        h.state_mut().app().state.dialogs.current.is_some()
    });
    settle(&mut h);
    let tabs = h.state_mut().app().state.tabs.tabs.len();
    assert_eq!(painted(&mut h, "remote-page"), 0, "not before the answer");
    h.get_all_by_label("Load").last().unwrap().click();
    wait(&mut h, "page in the note", |h| {
        painted(h, "remote-page") == 1
    });
    assert_eq!(painted(&mut h, "remote"), 0);
    let st = &h.state_mut().app().state;
    assert_eq!(st.tabs.tabs.len(), tabs, "no new tab");
    assert!(st.tabs.tabs.iter().all(|t| t.web.is_none()));
    shot(&mut h, "remote-embed-inline");
}

#[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
#[test]
fn a_trusted_folder_shows_its_pages_without_a_click() {
    let fx = Fx::new();
    let p = note(&fx);
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.web.helper = Some(fx.notes().join("no-helper"));
    h.state_mut().app().state.config.trusted_folders =
        vec![fx.notes().join("web").to_string_lossy().into_owned()];
    open(&mut h, &p, ViewMode::Preview);
    wait(&mut h, "page in the note", |h| {
        painted(h, "remote-page") == 1
    });
    assert!(h.query_by_label(LOAD).is_none());

    h.state_mut().app().state.config.module_webview = false;
    wait(&mut h, "no page while browser tabs are off", |h| {
        painted(h, "remote-page") == 0 && h.query_by_label("Open in browser").is_some()
    });
    h.state_mut().app().state.config.module_webview = true;
    wait(&mut h, "page again", |h| painted(h, "remote-page") == 1);
}

#[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
#[test]
fn an_embedded_page_in_a_second_window_offers_the_system_browser() {
    let fx = Fx::new();
    let p = note(&fx);
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    host_windows(&mut h);
    open(&mut h, &p, ViewMode::Preview);
    wait(&mut h, "placeholder", |h| h.query_by_label(LOAD).is_some());
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().map(|t| t.id).expect("tab");
    st.commands.push(Command::Dock(DockOp::NewWindow));
    h.step();
    let Some(Area::Window(id)) = area_of(&mut h, tab) else {
        panic!("the note moved into a window");
    };
    let vid = egui::ViewportId::from_hash_of(("dock_window", id));
    let pass = |h: &mut H, events: Vec<egui::Event>| {
        let cb = h
            .output()
            .viewport_output
            .get(&vid)
            .and_then(|v| v.viewport_ui_cb.clone())
            .expect("the window is a deferred viewport");
        let input = window_input(vid, h.ctx.input(|i| i.time), events);
        run_deferred(h, &cb, input)
    };
    let mut button = None;
    wait(&mut h, "button in the window", |h| {
        let out = pass(h, vec![]);
        for (_, n) in out
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|u| &u.nodes)
        {
            assert_ne!(
                n.label(),
                Some(LOAD),
                "nothing can load into a second window"
            );
            if n.label() == Some("Open in system browser") {
                button = n.bounds();
            }
        }
        button.is_some()
    });
    let b = button.expect("bounds");
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    for pressed in [true, false] {
        pass(
            &mut h,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let commands = &h.state_mut().app().state.commands;
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::OpenUrl(u) if u == URL)),
        "{commands:?}"
    );
}

#[cfg(not(all(feature = "webview", any(windows, target_os = "linux"))))]
#[test]
fn remote_embeds_in_a_trusted_folder_open_with_one_click() {
    let fx = Fx::new();
    let p = note(&fx);
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.config.trusted_folders =
        vec![fx.notes().join("web").to_string_lossy().into_owned()];
    open(&mut h, &p, ViewMode::Preview);
    wait(&mut h, "placeholder", |h| h.query_by_label(LOAD).is_some());
    settle(&mut h);
    leave_clicks_queued(&mut h);
    h.get_by_label(LOAD).click();
    let mut clicked = false;
    for _ in 0..6 {
        h.step();
        let st = &h.state_mut().app().state;
        clicked |= st
            .commands
            .iter()
            .any(|c| matches!(c, Command::LoadRemote { url, .. } if url == URL));
    }
    assert!(clicked, "the click asks to load");
    assert!(h.state_mut().app().state.dialogs.current.is_none());
}

#[test]
fn html_files_show_source_beside_a_read_only_simplified_preview() {
    let fx = Fx::new();
    let p = fx.notes().join("page.html");
    let html = "<!DOCTYPE html><html><head><title>T</title><script>document.write('EVIL')</script>\
        <style>p{color:red}</style></head><body><h1>Hello page</h1><p>Some <b>bold</b> text</p>\
        <ul><li>one</li><li>two</li></ul></body></html>\n";
    std::fs::write(&p, html).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    open(&mut h, &p, ViewMode::Split);
    wait(&mut h, "converted preview", |h| {
        h.state_mut().app().state.ui.md_preview.parsed(&p).is_some()
    });
    settle(&mut h);
    {
        let st = &mut h.state_mut().app().state;
        assert_eq!(st.tabs.active_tab().map(|t| t.view), Some(ViewMode::Split));
        assert_eq!(st.docs.get(&p).map(|d| d.text.as_str()), Some(html));
        let (_, doc) = st.ui.md_preview.parsed(&p).expect("parsed");
        assert!(matches!(
            &doc.blocks[0].kind,
            BlockKind::Heading { content, .. } if content.text == "Hello page"
        ));
        let all: String = doc.blocks.iter().map(|b| format!("{:?}", b.kind)).collect();
        assert!(!all.contains("EVIL") && !all.contains("color:red"), "{all}");
    }
    assert!(h.query_by_label("Open in browser").is_some());
    shot(&mut h, "html-file-split");

    {
        let st = &mut h.state_mut().app().state;
        let d = st.docs.get_mut(&p).expect("doc");
        let i = d.text.find("Hello page").expect("heading");
        d.apply_edit(i..i + 5, "Changed");
    }
    wait(&mut h, "preview follows the source", |h| {
        h.state_mut()
            .app()
            .state
            .ui
            .md_preview
            .parsed(&p)
            .is_some_and(|(_, d)| {
                matches!(&d.blocks[0].kind, BlockKind::Heading { content, .. } if content.text == "Changed page")
            })
    });
}

#[test]
fn html_pages_without_rich_tags_still_preview() {
    let fx = Fx::new();
    let pages = [
        ("p.html", "<p>Hello</p><p>World</p>", "Hello"),
        ("pre.html", "<pre>let x = 1;</pre>", "let x = 1;"),
        ("div.html", "<div>Just a div</div>", "Just a div"),
    ];
    for (name, html, _) in pages {
        std::fs::write(fx.notes().join(name), html).expect("write");
    }
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    for (name, _, want) in pages {
        let p = fx.notes().join(name);
        open(&mut h, &p, ViewMode::Preview);
        wait(&mut h, name, |h| {
            h.state_mut()
                .app()
                .state
                .ui
                .md_preview
                .parsed(&p)
                .is_some_and(|(_, d)| {
                    d.blocks.iter().any(|b| match &b.kind {
                        BlockKind::Paragraph(i) => i.text == want,
                        BlockKind::Code { text, .. } => text.trim_end() == want,
                        _ => false,
                    })
                })
        });
    }
    assert!(h.query_by_label_contains("No text in this page").is_none());
}
