use crate::common::*;
use egui::{Key, Modifiers};
use iron_sheets::command::Command;
use iron_sheets::preview::markdown::codehl::SyntectHighlighter;
use iron_sheets_app_core::platform::Waker;
use iron_sheets_app_core::services::CodeHighlighter;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

fn big_note(mb: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < mb << 20 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i}: Lorem ipsum **dolor** sit amet, *consectetur* adipiscing [[Ideas]] and `code` with $x^{i}$ and a [link](https://example.org).\n\n- item one {i}\n- [ ] task {i}\n\n```rust\nfn main() {{ println!(\"{i}\"); }}\n```\n\n> quote {i} with a little more text\n\n| a | b |\n|---|---|\n| {i} | 2 |\n\n"
        ));
        i += 1;
    }
    s.push_str("THE END\n");
    s
}

fn coloured(img: &image::RgbaImage) -> f32 {
    let (w, h) = img.dimensions();
    let (mut n, mut c) = (0usize, 0usize);
    for y in (100..h - 40).step_by(2) {
        for x in (320..w.min(1000)).step_by(2) {
            let p = img.get_pixel(x, y).0;
            n += 1;
            if i32::from(p[..3].iter().max().copied().unwrap_or(0))
                - i32::from(p[..3].iter().min().copied().unwrap_or(0))
                > 60
            {
                c += 1;
            }
        }
    }
    c as f32 / n as f32
}

fn render(h: &mut egui_kittest::Harness<'static, Slot>) -> image::RgbaImage {
    let _g = GPU_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    h.render().expect("render")
}

#[test]
fn five_mb_note_is_highlighted_where_it_is_visible() {
    let fx = Fx::new();
    let text = big_note(5);
    let path = fx.notes().join("Big5.md");
    std::fs::write(&path, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Source));
    }
    settle(&mut h);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(0..0);
    for _ in 0..8 {
        h.step();
    }
    let top = render(&mut h);
    shot(&mut h, "bignote-1-top");
    assert!(
        coloured(&top) > 0.002,
        "highlighted at the top: {}",
        coloured(&top)
    );
    let mid = text[..text.len() / 2].rfind("```rust").expect("fence") + 8;
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .pending_cursor = Some(mid..mid);
    for _ in 0..10 {
        h.step();
    }
    let middle = render(&mut h);
    shot(&mut h, "bignote-2-middle");
    assert!(
        coloured(&middle) > 0.002,
        "highlighted in the middle: {}",
        coloured(&middle)
    );
    h.key_press_modifiers(Modifiers::CTRL, Key::End);
    for _ in 0..10 {
        h.step();
    }
    let end = render(&mut h);
    shot(&mut h, "bignote-3-end");
    assert!(
        coloured(&end) > 0.002,
        "highlighted at the end: {}",
        coloured(&end)
    );
    let st = &mut h.state_mut().app().state;
    let id = st.tabs.active_tab().expect("tab").id;
    let s = st.ui.editor.stats(id).expect("stats");
    assert_eq!(s.chars, text.chars().count());
    assert!(
        s.placeholders > 1000,
        "the rest of the note is still estimated: {s:?}"
    );
}

struct LateWaker;

impl Waker for LateWaker {
    fn wake(&self) {}
}

#[test]
fn idle_frames_lay_out_the_paragraphs_around_the_viewport_and_then_stop() {
    let fx = Fx::new();
    let text = big_note(1);
    let path = fx.notes().join("Big1.md");
    std::fs::write(&path, &text).expect("write");
    let late: std::sync::Arc<dyn Waker> = std::sync::Arc::new(LateWaker);
    let hl = SyntectHighlighter::shared(&late);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let app_hl = SyntectHighlighter::shared(&h.state_mut().app().state.waker);
    assert!(
        std::sync::Arc::ptr_eq(&hl, &app_hl),
        "the app uses the late waker"
    );
    for k in 0..4 {
        hl.get(
            "rust",
            &format!("fn busy_{k}() {{ let x = 1; }}\n").repeat(1500),
        );
    }
    {
        let st = &mut h.state_mut().app().state;
        st.indexer.wait_idle(std::time::Duration::from_secs(20));
        st.commands.push(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Source));
    }
    let placeholders = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let st = &mut h.state_mut().app().state;
        let id = st.tabs.active_tab().expect("tab").id;
        st.ui.editor.stats(id).expect("stats").placeholders
    };
    h.step();
    while h.state_mut().app().state.is_active_tab_loading() {
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.step();
    }
    h.step();
    let p0 = placeholders(&mut h);
    let mut n = 0;
    loop {
        let quiet = background_work(&mut h).is_empty();
        h.step();
        n += 1;
        if n >= 40 && quiet && !wants_immediate_repaint(&h) {
            break;
        }
        assert!(n < 4000, "idle work never stopped");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let p1 = placeholders(&mut h);
    let total = text.matches('\n').count() + 1;
    assert!(
        p1 <= p0 && total - p1 > 100,
        "idle frames laid the units around the viewport out: {p0} -> {p1} of {total}"
    );
    for _ in 0..20 {
        h.step();
    }
    let p2 = placeholders(&mut h);
    assert_eq!(
        p1, p2,
        "no more idle work once the window around the viewport is exact"
    );
    assert!(p2 > 1000, "far paragraphs stay estimated: {p2}");
}

#[test]
fn after_a_resize_the_heights_settle_without_input_and_repaints_stop() {
    let fx = Fx::new();
    let path = fx.notes().join("Big1.md");
    std::fs::write(&path, big_note(1)).expect("write");
    let open = |w: f32| {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        h.set_size(egui::vec2(w, 720.0));
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: path.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Source));
        h.step();
        while h.state_mut().app().state.is_active_tab_loading() {
            std::thread::sleep(Duration::from_millis(2));
            h.step();
        }
        h.ctx
            .all_styles_mut(|s| s.visuals.text_cursor.blink = false);
        h
    };
    let quiet = |h: &mut egui_kittest::Harness<'static, Slot>| {
        for n in 0..600 {
            h.step();
            let causes = h.ctx.repaint_causes();
            if causes.is_empty() {
                return n;
            }
            if causes.iter().all(|c| c.file.ends_with("app.rs")) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        panic!("still repainting: {:?}", h.ctx.repaint_causes());
    };
    let rows = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let st = &mut h.state_mut().app().state;
        let id = st.tabs.active_tab().expect("tab").id;
        st.ui.editor.stats(id).expect("stats").rows
    };
    let mut h = open(1100.0);
    quiet(&mut h);
    h.set_size(egui::vec2(700.0, 720.0));
    h.step();
    let frames = quiet(&mut h);
    let got = rows(&mut h) as f32;
    drop(h);
    let mut fresh = open(700.0);
    quiet(&mut fresh);
    let want = rows(&mut fresh) as f32;
    eprintln!("after the resize: {frames} frames, rows {got} vs {want} opened at that width");
    assert!(
        (got - want).abs() < want * 0.02,
        "every unit laid out or estimated at the new width: {got} vs {want}"
    );
}

fn preview_panes(same: bool) -> Vec<(f32, [f32; 3])> {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1500.0, 720.0));
    h.ctx
        .all_styles_mut(|s| s.visuals.text_cursor.blink = false);
    let paths = ["P1.md", "P2.md"].map(|n| fx.notes().join(n));
    for p in &paths {
        std::fs::write(p, &big_note(1)[..60_000]).expect("write");
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p.clone(),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
    }
    let st = &mut h.state_mut().app().state;
    st.config.sidebar_visible = false;
    if same {
        st.tabs.tabs[1].path = paths[0].clone();
    }
    let ids = [st.tabs.tabs[0].id, st.tabs.tabs[1].id];
    use iron_sheets_app_core::layout::{Area, Place, Side};
    let place = Place::Edge {
        area: Area::Main,
        side: Side::Right,
    };
    st.ui.dock.layout.move_tabs(&ids[..1], place, 0.3);
    h.step();
    h.set_size(egui::vec2(1000.0, 720.0));
    let n = (0..400).find(|_| {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
        h.ctx.repaint_causes().is_empty()
    });
    assert!(n.is_some(), "{:?}", h.ctx.repaint_causes());
    shot(&mut h, "preview_two_widths_one_note");
    let st = &h.state_mut().app().state;
    ids.iter()
        .map(|id| {
            let t = st.tabs.tabs.iter().find(|t| t.id == *id).expect("tab");
            let s = &t.preview_scroll;
            (s.content_h, [3.0, 20.0, 60.0].map(|l| s.map.y_for_line(l)))
        })
        .collect()
}

#[test]
fn one_note_in_two_previews_of_different_width_settles_with_a_layout_for_each() {
    let two = preview_panes(true);
    assert_ne!(two[0].0, two[1].0, "the panes differ");
    assert_eq!(two, preview_panes(false));
}
