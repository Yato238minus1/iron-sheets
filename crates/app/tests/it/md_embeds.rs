use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut iron_sheets::AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, mut cond: impl FnMut(&mut H) -> bool) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    shot(h, "md-embeds-timeout");
    panic!("timed out waiting for: {what}");
}

fn png(p: &Path, w: u32) {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).expect("dir");
    }
    image::RgbImage::from_pixel(w, 40, image::Rgb([200, 40, 40]))
        .save(p)
        .expect("png");
}

fn write(p: &Path, text: &str) {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).expect("dir");
    }
    std::fs::write(p, text).expect("write");
}

fn open(h: &mut H, p: &Path, view: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(view));
    settle(h);
}

fn vault() -> (Fx, PathBuf) {
    let fx = Fx::new();
    let dir = fx.notes();
    png(&dir.join("assets").join("Datenmodell · Entitäten.png"), 150);
    png(&dir.join("assets").join("far.png"), 160);
    png(&dir.join("assets").join("Gru\u{308}n.png"), 190);
    png(&dir.join("assets").join("near.png"), 170);
    png(&dir.join("sub").join("near.png"), 180);
    write(
        &dir.join("other").join("Embedded Note.md"),
        "# Top\n\n[whole](https://whole.test)\n\n## Second part\n\n[part](https://part.test)\n",
    );
    write(
        &dir.join("assets").join("Twin.md"),
        "[wrong](https://wrong.test)\n",
    );
    write(
        &dir.join("sub").join("Twin.md"),
        "[right](https://right.test)\n",
    );
    let p = dir.join("sub").join("Host.md");
    write(
        &p,
        "Start\n\n![](../assets/Datenmodell · Entitäten.png)\n\n![](far.png)\n\n![](../assets/Gr\u{fc}n.png)\n\n![](near.png)\n\n![](Twin.md)\n\n![](<Embedded Note.md#Second part>)\n\nEnd\n",
    );
    (fx, p)
}

fn hit(h: &mut H, what: &str) -> bool {
    st(h).ui.md_preview.hits.iter().any(|(_, k)| k == what)
}

fn known(h: &mut H, p: &Path) -> bool {
    st(h).ui.md_preview.texture_size(p).is_some()
}

#[test]
fn markdown_images_embed_like_the_wiki_form_in_the_preview() {
    let (fx, p) = vault();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open(&mut h, &p, ViewMode::Preview);
    let assets = fx.notes().join("assets");
    wait(&mut h, "a hand-written path with spaces", |h| {
        known(h, &assets.join("Datenmodell · Entitäten.png"))
    });
    wait(&mut h, "a name found in another folder", |h| {
        known(h, &assets.join("far.png"))
    });
    wait(&mut h, "the other Unicode form", |h| {
        known(h, &assets.join("Gru\u{308}n.png"))
    });
    wait(&mut h, "the file beside the note", |h| {
        known(h, &fx.notes().join("sub").join("near.png"))
    });
    assert!(!known(&mut h, &assets.join("near.png")), "relative first");
    wait(&mut h, "the note beside the host", |h| {
        hit(h, "link:https://right.test")
    });
    wait(&mut h, "a section found by name", |h| {
        hit(h, "link:https://part.test")
    });
    assert!(!hit(&mut h, "link:https://wrong.test"));
    assert!(!hit(&mut h, "link:https://whole.test"));
    settle(&mut h);
    shot(&mut h, "md-embeds-preview");
}

#[test]
fn markdown_images_embed_like_the_wiki_form_in_live() {
    let (fx, p) = vault();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open(&mut h, &p, ViewMode::Live);
    let assets = fx.notes().join("assets");
    for f in ["Datenmodell · Entitäten.png", "far.png", "Gru\u{308}n.png"] {
        wait(&mut h, f, |h| known(h, &assets.join(f)));
    }
    let near = fx.notes().join("sub").join("near.png");
    wait(&mut h, "near", |h| known(h, &near));
    let twin = fx.notes().join("sub").join("Twin.md");
    wait(&mut h, "the note beside the host is open", |h| {
        st(h).docs.get(&twin).is_some()
    });
    let named = fx.notes().join("other").join("Embedded Note.md");
    wait(&mut h, "the note found by name is open", |h| {
        st(h).docs.get(&named).is_some()
    });
    assert!(!known(&mut h, &assets.join("near.png")), "relative first");
    settle(&mut h);
    shot(&mut h, "md-embeds-live");
}

#[test]
fn accepting_a_folder_keeps_the_list_open_for_it() {
    let (fx, _) = vault();
    let p = fx.notes().join("Type.md");
    write(&p, "\n");
    for click in [false, true] {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        open(&mut h, &p, ViewMode::Source);
        h.get_by_role(Role::MultilineTextInput).click();
        settle(&mut h);
        if let Some(t) = st(&mut h).tabs.active_tab_mut() {
            t.pending_cursor = Some(0..0);
        }
        settle(&mut h);
        for c in "![](ass".chars() {
            h.event(Event::Text(c.to_string()));
            h.step();
        }
        wait(&mut h, "the folder is offered", |h| {
            h.query_by_label_contains("assets/").is_some()
        });
        if click {
            h.get_by_label_contains("assets/").click();
            settle(&mut h);
        } else {
            h.key_press_modifiers(Modifiers::NONE, Key::Tab);
        }
        wait(&mut h, "the folder's files are offered", |h| {
            h.query_all_by_label_contains("far.png").count() > 0
                && h.query_all_by_label_contains("Datenmodell").count() > 0
        });
        let t = st(&mut h).docs.get(&p).expect("doc").text.clone();
        assert!(t.starts_with("![](assets/"), "{t:?}");
        shot(&mut h, "md-path-folder");
        for c in "Daten".chars() {
            h.event(Event::Text(c.to_string()));
            h.step();
        }
        settle(&mut h);
        h.key_press_modifiers(Modifiers::NONE, Key::Enter);
        settle(&mut h);
        let t = st(&mut h).docs.get(&p).expect("doc").text.clone();
        assert!(
            t.starts_with("![](assets/Datenmodell%20·%20Entitäten.png)\n"),
            "{t:?}"
        );
        write(&p, "\n");
    }
}
