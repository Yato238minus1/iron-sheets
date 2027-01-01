use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn open(fx: &Fx, text: &str, mode: ViewMode) -> H {
    let p = fx.notes().join("Host.md");
    std::fs::write(&p, text).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(mode));
    settle(&mut h);
    wait_background_idle(&mut h);
    h
}

fn wait(h: &mut H, what: &str, cond: impl Fn(&mut H) -> bool) {
    for _ in wait_frames() {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timeout: {what}");
}

fn hit(h: &mut H, label: &str) -> Option<egui::Rect> {
    st(h)
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l == label)
        .map(|(r, _)| *r)
}

fn png(path: &std::path::Path, w: u32, h: u32) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    let mut img = image::RgbaImage::new(w, h);
    for px in img.pixels_mut() {
        *px = image::Rgba([30, 160, 90, 255]);
    }
    img.save(path).expect("png");
}

fn caret(h: &mut H, byte: usize) -> egui::Rect {
    let id = st(h).tabs.active_tab().expect("tab").id;
    st(h).ui.editor.caret_rect(id, byte).expect("laid out")
}

struct Lock {
    held: Arc<AtomicBool>,
    release: std::sync::mpsc::SyncSender<()>,
}

fn lock_index(h: &mut H) -> Lock {
    let ix = st(h).indexer.index();
    let held = Arc::new(AtomicBool::new(false));
    let (release, rx) = std::sync::mpsc::sync_channel::<()>(1);
    let flag = held.clone();
    std::thread::spawn(move || {
        let g = ix.write();
        flag.store(true, Ordering::SeqCst);
        let _ = rx.recv_timeout(Duration::from_secs(20));
        flag.store(false, Ordering::SeqCst);
        drop(g);
    });
    while !held.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(1));
    }
    Lock { held, release }
}

fn paste(h: &mut H, at: usize) -> String {
    let note = paste_only(h, at);
    wait(h, "embed inserted", |h| {
        st(h)
            .docs
            .get(&note)
            .is_some_and(|d| d.text.contains("![[Pasted image "))
    });
    st(h).docs.get(&note).expect("doc").text.clone()
}

fn paste_only(h: &mut H, at: usize) -> std::path::PathBuf {
    h.get_by_role(Role::MultilineTextInput).click();
    settle(h);
    if let Some(t) = st(h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(h);
    let img = egui::ColorImage::filled([120, 90], egui::Color32::from_rgb(200, 40, 40));
    h.event(Event::PasteImage(Arc::new(img)));
    st(h).tabs.active_path().expect("note").to_path_buf()
}

fn open_file(fx: &Fx, name: &str, text: &str) -> H {
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    wait_background_idle(&mut h);
    h
}

#[cfg(feature = "typst")]
#[test]
fn a_picture_pasted_into_a_typst_note_is_written_and_shown() {
    let fx = Fx::new();
    let mut h = open_file(&fx, "Paper.typ", "= Paper\n\n");
    let note = paste_only(&mut h, "= Paper\n\n".len());
    wait(&mut h, "image call inserted", |h| {
        let d = st(h).docs.get(&note);
        d.is_some_and(|d| d.text.contains("#image(\""))
    });
    let text = st(&mut h).docs.get(&note).expect("doc").text.clone();
    let rel = text
        .split('"')
        .nth(1)
        .expect("a plain string as path")
        .to_string();
    assert!(rel.starts_with("assets/Pasted image "), "{text}");
    assert!(fx.notes().join(&rel).is_file(), "{rel}");
    wait_background_idle(&mut h);
    settle(&mut h);
    wait(&mut h, "compiled", |h| {
        let s = st(h);
        let tab = s.tabs.active_tab().expect("tab");
        let at = s.docs.get(&tab.path).map(|d| d.version);
        let doc = s.ui.typst_preview.doc_id(tab.id);
        let snap = doc.and_then(|id| s.typst.document(id));
        snap.is_some_and(|d| d.ok && Some(d.version) == at)
    });
    wait_background_idle(&mut h);
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    shot(&mut h, "u11-typst-paste");
    assert!(
        h.query_by_label_contains("file not found").is_none(),
        "the picture compiles"
    );
}

#[test]
fn a_picture_pasted_into_another_kind_of_file_says_why_nothing_happened() {
    let fx = Fx::new();
    let mut h = open_file(&fx, "code.rs", "fn main() {}\n");
    let note = paste_only(&mut h, 0);
    settle(&mut h);
    let said = st(&mut h).status.current().map(|m| m.text.clone());
    assert_eq!(
        said.as_deref(),
        Some("Images can be pasted into Markdown and Typst notes only")
    );
    let text = &st(&mut h).docs.get(&note).expect("doc").text;
    assert_eq!(text, "fn main() {}\n");
    assert!(!fx.notes().join("assets").exists());
}

#[test]
fn a_pasted_image_shows_in_the_preview_before_the_index_knows_it_and_its_link_resolves() {
    let fx = Fx::new();
    let text = "# T\n\nbefore\n\n";
    let mut h = open(&fx, text, ViewMode::Split);
    let lock = lock_index(&mut h);
    let now = paste(&mut h, text.len());
    wait(&mut h, "the pasted image is shown in the preview", |h| {
        hit(h, "image").is_some()
    });
    assert!(
        lock.held.load(Ordering::SeqCst),
        "shown while the index is still locked"
    );
    shot(&mut h, "u5-pasted-preview");
    let _ = lock.release.send(());
    settle(&mut h);
    wait_background_idle(&mut h);
    let link = now.find("![[").expect("link");
    let at = caret(&mut h, link).center() + egui::vec2(3.0, 0.0);
    h.event(Event::PointerMoved(at));
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    wait(&mut h, "popup", |h| {
        st(h).ui.page_popup.is_open() && h.query_by_label_contains("Loading").is_none()
    });
    for _ in 0..20 {
        h.step();
    }
    assert!(
        h.query_by_label_contains("Note not found").is_none(),
        "the pasted image's link resolves in the hover popup"
    );
    shot(&mut h, "u5-pasted-popup");
}

#[test]
fn a_pasted_image_shows_in_live_mode_before_the_index_knows_it() {
    let fx = Fx::new();
    let text = "top\n\n";
    let mut h = open(&fx, text, ViewMode::Live);
    let lock = lock_index(&mut h);
    let now = paste(&mut h, text.len());
    let link = now.find("![[").expect("link");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    wait(&mut h, "the pasted image is shown in live mode", |h| {
        caret(h, link).height() > 92.0
    });
    settle(&mut h);
    assert!(
        lock.held.load(Ordering::SeqCst),
        "shown while the index is still locked"
    );
    shot(&mut h, "u5-pasted-live");
    let _ = lock.release.send(());
}

#[test]
fn a_wiki_image_whose_file_appears_later_shows_once_indexed() {
    let fx = Fx::new();
    let text = "# T\n\n![[late.png]]\n\nSee ![[later.png]] here.\n";
    let mut h = open(&fx, text, ViewMode::Preview);
    assert!(hit(&mut h, "image").is_none() && hit(&mut h, "slot").is_none());
    png(&fx.notes().join("assets").join("late.png"), 64, 48);
    png(&fx.notes().join("assets").join("later.png"), 30, 20);
    wait(&mut h, "both images shown", |h| {
        hit(h, "image").is_some() && hit(h, "slot").is_some()
    });
    shot(&mut h, "u5-late-preview");
}

#[test]
fn a_failed_live_image_retries_when_its_file_appears() {
    let fx = Fx::new();
    let text = "top\n\n![[late.png]]\n\nend\n";
    let mut h = open(&fx, text, ViewMode::Live);
    let at = text.find("![[").expect("link");
    let line = caret(&mut h, 0).height();
    assert!(
        (caret(&mut h, at).height() - line).abs() < 1.0,
        "missing: {} vs a line of {line}",
        caret(&mut h, at).height()
    );
    png(&fx.notes().join("assets").join("late.png"), 64, 48);
    wait(&mut h, "the image is shown", |h| {
        (caret(h, at).height() - 56.0).abs() < 1.5
    });
    settle(&mut h);
    shot(&mut h, "u5-late-live");
}

#[test]
fn an_image_rewritten_on_disk_shows_its_new_pixels() {
    let fx = Fx::new();
    let (pic, bad) = (fx.notes().join("pic.png"), fx.notes().join("bad.png"));
    png(&pic, 64, 48);
    std::fs::write(&bad, b"not a png").expect("write");
    let mut h = open(
        &fx,
        "# T\n\n![[pic.png]]\n\nSee ![[bad.png]] here.\n",
        ViewMode::Preview,
    );
    wait(&mut h, "image shown", |h| hit(h, "image").is_some());
    let before = hit(&mut h, "image").expect("image").size();
    assert!(
        (before - egui::vec2(64.0, 48.0)).length() < 1.0,
        "{before:?}"
    );
    assert!(
        hit(&mut h, "slot").is_none(),
        "a broken file shows no image"
    );
    std::thread::sleep(Duration::from_millis(20));
    png(&pic, 100, 30);
    png(&bad, 30, 20);
    wait(&mut h, "new size and the fixed image", |h| {
        hit(h, "image").is_some_and(|r| (r.size() - egui::vec2(100.0, 30.0)).length() < 1.0)
            && hit(h, "slot").is_some()
    });
    shot(&mut h, "u5-rewritten");
}

#[test]
fn an_image_rewritten_on_disk_shows_its_new_pixels_in_live_without_a_preview() {
    let fx = Fx::new();
    let pic = fx.notes().join("pic.png");
    png(&pic, 64, 48);
    let text = "# T\n\n![[pic.png]]\n\nend\n";
    let mut h = open(&fx, text, ViewMode::Live);
    let at = text.find("![[").expect("link");
    wait(&mut h, "the image is shown", |h| {
        (caret(h, at).height() - 56.0).abs() < 1.5
    });
    settle(&mut h);
    std::thread::sleep(Duration::from_millis(20));
    png(&pic, 100, 30);
    wait(&mut h, "the new aspect ratio", |h| {
        (caret(h, at).height() - 38.0).abs() < 1.5
    });
    settle(&mut h);
    shot(&mut h, "def2-rewritten-live");
}
