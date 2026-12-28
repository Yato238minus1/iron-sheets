use crate::common::*;
use egui::Event;
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::Path;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

pub(crate) fn note_100k() -> String {
    let nomath = std::env::var("PERF_NOMATH").is_ok();
    let mut s = String::new();
    let mut i = 0;
    while s.len() < 100 * 1024 {
        let math = if nomath {
            "no math".to_string()
        } else {
            format!("with inline math $x^{i} + y$")
        };
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i}: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor [[Ideas]] and `code`, {math} and a [link](https://example.org).\n\n- item one {i}\n- [ ] task {i}\n\n> quote {i} with a little more text in it\n\n"
        ));
        i += 1;
    }
    s
}

pub(crate) fn stats(mut v: Vec<Duration>) -> String {
    v.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    format!(
        "median {:.2} ms, p90 {:.2} ms, max {:.2} ms",
        ms(v[v.len() / 2]),
        ms(v[v.len() * 9 / 10]),
        ms(v[v.len() - 1])
    )
}

pub(crate) fn quiet(h: &mut H) {
    for _ in 0..40 {
        frame(h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn frame(h: &mut H, events: Vec<Event>) -> Duration {
    frame_w(h, events, 1100.0)
}

fn frame_w(h: &mut H, events: Vec<Event>, width: f32) -> Duration {
    let ctx = h.ctx.clone();
    ctx.disable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 720.0),
        )),
        events,
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let slot = h.state_mut();
    let t = Instant::now();
    let mut out = ctx.run_ui(input, |ui| slot.app().frame(ui));
    let _ = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
    let d = t.elapsed();
    out.textures_delta.clear();
    ctx.enable_accesskit();
    d
}

pub(crate) fn open(h: &mut H, p: &Path) -> Duration {
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
    let t = Instant::now();
    h.step();
    h.step();
    t.elapsed()
}

#[test]
fn perf_typing_100k_split_view() {
    run(ViewMode::Split);
}

#[test]
fn perf_typing_100k_source_only() {
    run(ViewMode::Source);
}

#[test]
fn perf_typing_100k_live() {
    run(ViewMode::Live);
}

#[test]
fn perf_typing_100k_blocks_live() {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < 100 * 1024 {
        s.push_str(&format!("## Section {i}\n\nParagraph {i} with **bold** text and more words.\n\n$$\nx_{i}^2 + y^2 = z^2\n$$\n\n```rust\nfn f{i}() {{}}\n```\n\n- [ ] task {i}\n\n"));
        i += 1;
    }
    run_with(ViewMode::Live, s, "100 KB blocks");
}

#[test]
fn perf_typing_100k_tables_live() {
    run_with(ViewMode::Live, tables_100k(), "100 KB tables");
}

#[test]
fn perf_typing_100k_in_a_table_cell_live() {
    let s = tables_100k();
    let mid = s.len() / 2;
    let at = s[mid..].find("| a").map_or(0, |k| mid + k + 3);
    run_at(ViewMode::Live, s, "100 KB tables, in a cell", Some(at));
}

#[test]
fn perf_typing_100k_math_live() {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < 100 * 1024 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i} with $a_{i} + b$ and $x^2 / y$ in a line of words.\n\nMore words, $sqrt(z)$ and $alpha + beta_{i}$ end.\n\n"
        ));
        i += 1;
    }
    run_with(ViewMode::Live, s, "100 KB math");
}

#[test]
fn perf_typing_1m_live() {
    run_with(ViewMode::Live, note_of(1024), "1 MB");
}

fn table_200() -> String {
    let mut s = String::from("# Big table\n\nSome words before the table.\n\n");
    s.push_str("| Id | Name | Value | Note | Link | Code |\n|-|:-|-:|:-:|-|-|\n");
    for i in 0..200 {
        let name = if i == 100 {
            "mid".to_string()
        } else {
            format!("name {i}")
        };
        s.push_str(&format!(
            "| r{i} | {name} | {} | **bold** {i} | [[Link]] | `x{i}` |\n",
            i * 7
        ));
    }
    s.push_str("\nSome words after the table.\n\n");
    s
}

#[test]
fn perf_typing_in_a_200_row_table_live() {
    let s = table_200();
    let at = s.find("| mid").map_or(0, |k| k + 5);
    run_at(
        ViewMode::Live,
        s.clone(),
        "200-row table, in a cell",
        Some(at),
    );
    let fx = Fx::new();
    let p = fx.notes().join("Table200.md");
    std::fs::write(&p, &s).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open(&mut h, &p);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    quiet(&mut h);
    let out = s.find("Some words before").unwrap_or(0) + 4;
    let mut frames = Vec::new();
    for k in 0..40 {
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            let c = if k % 2 == 0 { at } else { out };
            t.pending_cursor = Some(c..c);
        }
        frames.push(frame(&mut h, vec![]));
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(30));
    }
    eprintln!(
        "caret into / out of a 200-row table, Live: frame {}",
        stats(frames)
    );
}

fn tables_100k() -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < 100 * 1024 {
        s.push_str(&format!(
            "## Section {i}\n\nParagraph {i} with **bold** text and more words.\n\n| Name | Value | Note |\n|:-|-:|:-:|\n| a{i} | {i} | `x\\|y` |\n| **b** | 2 | [[Link]] |\n| c | 3 | - |\n| d | 4 | 1. |\n\n"
        ));
        i += 1;
    }
    s
}

#[test]
fn perf_typing_100k_preview_only() {
    run(ViewMode::Preview);
}

#[test]
fn perf_typing_100k_words_split_view() {
    let base = note_100k();
    let mut text = String::new();
    while text.split_whitespace().count() < 100_000 {
        text.push_str(&base);
    }
    eprintln!(
        "100k-words note: {} words, {} KB",
        text.split_whitespace().count(),
        text.len() / 1024
    );
    run_with(ViewMode::Split, text, "100k-words");
}

#[test]
fn perf_typing_100k_fences_source_only() {
    let mut text = String::new();
    let mut i = 0;
    while text.len() < 100 * 1024 {
        text.push_str(&format!("Paragraph {i}.\n\n```rust\nfn f{i}(x: i32) -> i32 {{ let s = \"a b\"; x + 1 }} // note {i}\n```\n\n```python\ndef g{i}(x):\n    return x + 1  # note {i}\n```\n\n"));
        i += 1;
    }
    run_with(ViewMode::Source, text, "100 KB fences");
}

#[test]
fn perf_typing_100k_20_fences_source_only() {
    let mut s = note_100k();
    for i in 0..20 {
        let at = s.len() / 21 * (i + 1);
        let at = s[at..].find("\n\n").map_or(s.len(), |k| at + k + 2);
        s.insert_str(
            at,
            "```rust\nfn main() {\n    let s = \"hi\"; // c\n    println!(\"{}\", 42);\n}\n```\n\n",
        );
    }
    run_with(ViewMode::Source, s, "100 KB 20 fences");
}

fn run(mode: ViewMode) {
    run_with(mode, note_100k(), "100 KB");
}

fn run_with(mode: ViewMode, text: String, label: &str) {
    run_at(mode, text, label, None);
}

fn run_at(mode: ViewMode, text: String, label: &str, at: Option<usize>) {
    let fx = Fx::new();
    let p = fx.notes().join("Big100k.md");
    std::fs::write(&p, &text).expect("write");
    let small = fx.notes().join("Small.md");
    std::fs::write(&small, "# Small\n\nA short note with [[Ideas]].\n").expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.sidebar_visible = std::env::var_os("PERF_NO_SIDEBAR").is_none();
    if std::env::var_os("PERF_EDITOR_RENDER").is_some() {
        o.config.editor_readable_width = true;
        o.config.source_code_bg = iron_sheets_core::config::SourceCodeBg::Line;
    }
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    let t_small = open(&mut h, &small);
    quiet(&mut h);
    let t_big = open(&mut h, &p);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    eprintln!(
        "open note (2 frames): small {:.2} ms, {label} {:.2} ms",
        t_small.as_secs_f64() * 1e3,
        t_big.as_secs_f64() * 1e3
    );
    quiet(&mut h);
    if std::env::var_os("PERF_FOLD_ALL").is_some() {
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::Fold(iron_sheets_app_core::fold::FoldOp::All));
        quiet(&mut h);
    }

    let mid = text.len() / 2;
    let mid = at.unwrap_or_else(|| {
        (0..=mid)
            .rev()
            .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
            .unwrap_or(0)
    });
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(mid..mid);
    }
    quiet(&mut h);
    let v0 = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&p)
        .map_or(0, |d| d.version);
    let mut key_frames = Vec::new();
    let mut next_frames = Vec::new();
    for k in 0..40 {
        let c = if k % 6 == 5 { " " } else { "a" };
        if mode == ViewMode::Preview {
            let at = mid + k;
            h.state_mut().app().state.commands.push(Command::ApplyEdit {
                path: p.clone(),
                range: at..at,
                insert: c.to_string(),
                select: None,
            });
            key_frames.push(frame(&mut h, vec![]));
        } else {
            key_frames.push(frame(&mut h, vec![Event::Text(c.to_string())]));
        }
        next_frames.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(30));
    }
    let v1 = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&p)
        .map_or(0, |d| d.version);
    assert!(v1 > v0, "typing reached the document");
    eprintln!(
        "typing in {label} note, {mode:?}: keystroke frame {}",
        stats(key_frames.clone())
    );
    eprintln!(
        "typing in {label} note, {mode:?}: following frame {}",
        stats(next_frames)
    );
    if at.is_some() {
        quiet(&mut h);
        let tab = |pressed| Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut tabs = Vec::new();
        for _ in 0..40 {
            tabs.push(frame(&mut h, vec![tab(true), tab(false)]));
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(30));
        }
        eprintln!("Tab in {label} note, {mode:?}: key frame {}", stats(tabs));
    }
    if mode != ViewMode::Preview {
        quiet(&mut h);
        let down = |pressed| Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut moves = Vec::new();
        for _ in 0..40 {
            moves.push(frame(&mut h, vec![down(true), down(false)]));
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(30));
        }
        eprintln!(
            "caret down in {label} note, {mode:?}: key frame {}",
            stats(moves)
        );
    }
    let mut idle = Vec::new();
    quiet(&mut h);
    for _ in 0..40 {
        idle.push(frame(&mut h, vec![]));
    }
    eprintln!("idle frame, {label} note, {mode:?}: {}", stats(idle));
    key_frames.sort();
    assert!(
        key_frames[key_frames.len() / 2] < Duration::from_millis(500),
        "typing far too slow"
    );
}

fn note_of(kb: usize) -> String {
    let base = note_100k();
    let mut s = String::new();
    while s.len() < kb * 1024 {
        s.push_str(&base);
    }
    s
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn open_breakdown(mode: ViewMode, kb: usize, resize: bool) {
    let fx = Fx::new();
    let text = if kb == 100 { note_100k() } else { note_of(kb) };
    let p = fx.notes().join("Big.md");
    std::fs::write(&p, &text).expect("write");
    let small = fx.notes().join("Small.md");
    std::fs::write(&small, "# Small\n\nA short note with [[Ideas]].\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    open(&mut h, &small);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    quiet(&mut h);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(mode));
    let t = Instant::now();
    let f1 = frame(&mut h, vec![]);
    let f2 = frame(&mut h, vec![]);
    let f3 = frame(&mut h, vec![]);
    let f4 = frame(&mut h, vec![]);
    eprintln!(
        "open {kb} KB {mode:?}: frame1 {:.2} ms, frame2 {:.2} ms, frame3 {:.2} ms, frame4 {:.2} ms, first two {:.2} ms",
        ms(f1),
        ms(f2),
        ms(f3),
        ms(f4),
        ms(f1 + f2)
    );
    let mut shown = vec![f1, f2, f3, f4];
    for _ in crate::common::wait_frames() {
        if h.state_mut().app().state.docs.get(&p).is_some() {
            break;
        }
        shown.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(2));
    }
    shown.push(frame(&mut h, vec![]));
    let worst = shown.iter().copied().max().unwrap_or_default();
    eprintln!(
        "open {kb} KB {mode:?}: shown after {} frames, {:.1} ms wall-clock; heaviest frame {:.2} ms",
        shown.len(),
        ms(t.elapsed()),
        ms(worst)
    );
    if resize {
        quiet(&mut h);
        let r1 = frame_w(&mut h, vec![], 1060.0);
        let r2 = frame_w(&mut h, vec![], 1060.0);
        let r3 = frame_w(&mut h, vec![], 1060.0);
        eprintln!(
            "resize (-40 px) with {kb} KB open, {mode:?}: resize frame {:.2} ms, next {:.2} ms, then {:.2} ms",
            ms(r1),
            ms(r2),
            ms(r3)
        );
    }
}

#[test]
fn perf_open_breakdown_100k() {
    open_breakdown(ViewMode::Source, 100, false);
    open_breakdown(ViewMode::Split, 100, true);
    open_breakdown(ViewMode::Preview, 100, false);
}

#[test]
fn perf_open_breakdown_1m() {
    open_breakdown(ViewMode::Source, 1024, true);
    open_breakdown(ViewMode::Split, 1024, false);
}

#[test]
fn perf_open_breakdown_large() {
    for kb in [1024, 5 * 1024] {
        for mode in [ViewMode::Source, ViewMode::Live, ViewMode::Preview] {
            open_breakdown(mode, kb, false);
        }
    }
}

#[test]
fn startup_first_frame() {
    let mut v = Vec::new();
    for _ in 0..15 {
        let fx = Fx::new();
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.restore_session = false;
        let t = Instant::now();
        let mut h = harness(o);
        h.step();
        v.push(t.elapsed());
    }
    eprintln!("STARTUP first frame (engine default): {}", stats(v));
}

#[test]
fn a_frame_with_5000_removed_files() {
    use iron_sheets_core::watch::FsEvent;
    for remembered in [100, 2000] {
        let fx = Fx::new();
        let dir = fx.notes().join("many");
        std::fs::create_dir(&dir).expect("mkdir");
        let files: Vec<_> = (0..5000).map(|i| dir.join(format!("n{i}.md"))).collect();
        for f in &files {
            std::fs::write(f, "text\n").expect("write");
        }
        let mut h = harness(fx.opts(vec![fx.notes()]));
        let st = &mut h.state_mut().app().state;
        assert!(st.indexer.wait_idle(Duration::from_secs(60)));
        for path in files[..10].iter().cloned() {
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::OpenPath {
                path,
                new_tab: true,
                line: None,
            });
            settle(&mut h);
        }
        quiet(&mut h);
        let st = &mut h.state_mut().app().state;
        st.watcher = None;
        st.tabs.recent = files[..50].to_vec();
        st.tabs.closed = files[50..80].iter().map(|f| f.clone().into()).collect();
        let spots = files.iter().map(|f| (f.clone(), Default::default()));
        st.tabs.spots.extend(spots.take(remembered));
        std::fs::remove_dir_all(&dir).expect("remove");
        let evs = files.iter().cloned().chain([dir]).map(FsEvent::Removed);
        let evs: Vec<_> = evs.collect();
        let t = Instant::now();
        iron_sheets::App::handle_fs(&mut h.state_mut().app().state, evs);
        let handled = t.elapsed();
        let next = frame(&mut h, vec![]);
        for _ in wait_frames() {
            frame(&mut h, vec![]);
            let st = &h.state_mut().app().state;
            let listed = st.journal.entries().len() >= files.len();
            if listed && st.tabs.closed.is_empty() && st.tabs.spots.is_empty() {
                break;
            }
        }
        let st = &mut h.state_mut().app().state;
        assert!(st.docs.iter().all(|d| d.deleted));
        assert!(st.tabs.closed.is_empty() && st.tabs.spots.is_empty());
        assert!(st.journal.entries().len() >= files.len());
        let evs = files.iter().cloned().map(FsEvent::Changed).collect();
        let t = Instant::now();
        iron_sheets::App::handle_fs(st, evs);
        eprintln!(
            "5000 files removed, {remembered} remembered: handled in {:.1} ms, next frame {:.1} ms; back again: {:.1} ms",
            ms(handled),
            ms(next),
            ms(t.elapsed())
        );
    }
}

#[test]
fn startup_index_ready_20k() {
    let fx = Fx::new();
    for d in 0..200 {
        let dir = fx.notes().join(format!("d{d:03}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for n in 0..100 {
            std::fs::write(
                dir.join(format!("n{d:03}-{n:03}.md")),
                format!("# N {n}\n\n[[n{d:03}-000]] #t{}\n", n % 5),
            )
            .expect("write");
        }
    }
    for run in ["cold", "warm"] {
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.restore_session = false;
        o.index_start_timeout = Duration::from_secs(1);
        let t = Instant::now();
        let mut h = harness(o);
        let mut frames = Vec::new();
        while h.state_mut().app().state.indexer.status().scanning {
            assert!(t.elapsed() < Duration::from_secs(60), "index never ready");
            let f = Instant::now();
            h.step();
            frames.push(f.elapsed());
        }
        let ready = t.elapsed();
        if frames.is_empty() {
            frames.push(Duration::ZERO);
        }
        eprintln!(
            "STARTUP index ready 20k ({run}): {:.1} ms, frames while indexing: {}",
            ms(ready),
            stats(frames)
        );
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(30));
    }
}

#[test]
fn perf_typing_in_an_embed_100k_live() {
    let fx = Fx::new();
    let body = note_100k();
    let mut text = String::new();
    for i in 0..5 {
        text.push_str(&format!("Line {i} above an embed.\n\n![[E{i}]]\n\n"));
    }
    let step = body.len() / 15;
    for (k, chunk) in body.as_bytes().chunks(step).enumerate() {
        text.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        text.push_str(&format!("\n\n![[E{}]]\n\n", 5 + k.min(14)));
    }
    for i in 0..20 {
        std::fs::write(
            fx.notes().join(format!("E{i}.md")),
            format!("# Embedded {i}\n\nA few lines of **text** in embed {i}.\nAnother line.\n"),
        )
        .expect("write");
    }
    let p = fx.notes().join("Host100k.md");
    std::fs::write(&p, &text).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.state_mut().app().state.config.default_view = ViewMode::Live;
    let t_open = open(&mut h, &p);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    quiet(&mut h);
    let views = h.state_mut().app().state.ui.editor.embed_views().len();
    eprintln!(
        "open 100 KB note with 20 embeds, Live (2 frames): {:.2} ms, {views} box views",
        ms(t_open)
    );
    assert!(
        views >= 4,
        "the boxes on the first screen have views: {views}"
    );
    let e0 = fx.notes().join("E0.md");
    let id = h
        .state_mut()
        .app()
        .state
        .ui
        .editor
        .embed_views()
        .into_iter()
        .find(|v| v.1 == e0)
        .map(|v| v.0)
        .expect("E0's box");
    let at = h
        .state_mut()
        .app()
        .state
        .ui
        .editor
        .caret_rect(id, 20)
        .expect("laid out")
        .center();
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut h, vec![Event::PointerMoved(at)]);
    frame(&mut h, vec![press(true)]);
    frame(&mut h, vec![press(false)]);
    quiet(&mut h);
    let v0 = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&e0)
        .map_or(0, |d| d.version);
    let mut keys = Vec::new();
    for k in 0..40 {
        keys.push(frame(
            &mut h,
            vec![Event::Text(if k % 6 == 5 { " " } else { "a" }.into())],
        ));
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&e0)
            .is_some_and(|d| d.version > v0),
        "typing reached the embedded note"
    );
    eprintln!(
        "typing in an embed box, 100 KB host with 20 embeds: keystroke frame {}",
        stats(keys)
    );
    let key = |k, pressed| Event::Key {
        key: k,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let (mut outs, mut ins) = (Vec::new(), Vec::new());
    for _ in 0..20 {
        frame(
            &mut h,
            vec![
                key(egui::Key::ArrowUp, true),
                key(egui::Key::ArrowUp, false),
            ],
        );
        frame(
            &mut h,
            vec![
                key(egui::Key::ArrowUp, true),
                key(egui::Key::ArrowUp, false),
            ],
        );
        outs.push(frame(
            &mut h,
            vec![
                key(egui::Key::ArrowUp, true),
                key(egui::Key::ArrowUp, false),
            ],
        ));
        frame(&mut h, vec![]);
        ins.push(frame(
            &mut h,
            vec![
                key(egui::Key::ArrowDown, true),
                key(egui::Key::ArrowDown, false),
            ],
        ));
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!(
        "caret out of an embed box (Up): {}; into it (Down): {}",
        stats(outs),
        stats(ins)
    );
    let mut idle = Vec::new();
    quiet(&mut h);
    for _ in 0..40 {
        idle.push(frame(&mut h, vec![]));
    }
    eprintln!(
        "idle frame, 100 KB host with 20 embeds, Live: {}",
        stats(idle)
    );
}
