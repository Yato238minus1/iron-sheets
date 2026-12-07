use crate::common::*;
use egui::{Event, Modifiers, PointerButton, pos2, vec2};
use egui_kittest::Harness;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SHOWCASE: &str = "---\ntitle: Showcase\n---\n\n# Heading one\n\n## Heading two\n\n### Heading three\n\nA paragraph with **bold**, *italic*, ~~strike~~, `inline code`, ==highlight==, H~2~O, x^2^, <kbd>Ctrl</kbd>, #tag and a [web link](https://example.org) plus [[Ideas]] and [[Missing Note]] and a footnote[^1].\nSecond line of the same paragraph, soft broken.\n\n- bullet one\n- bullet two\n  - nested bullet\n    - deeper\n\n1. first\n2. second\n\n- [ ] open task\n- [x] done task\n\n> A quote\n>\n> spanning two paragraphs\n\n> [!NOTE]\n> A GitHub alert\n\n> [!WARNING] Custom title\n> Careful now\n\n```rust\nfn main() {\n    println!(\"a very long line of code that is certainly wider than half of the preview pane so a scroll bar appears\");\n}\n```\n\n| Left | Center | Right |\n|:-----|:------:|------:|\n| a | b | c |\n| longer cell | [[Plan]] | 3 |\n\n---\n\nInline math $a^2 + b^2 = c^2$ in a sentence.\n\n$$\\int_0^1 x dx$$\n\n![pic](../journal/picture.png)\n\n![[picture.png]]\n\n<div>raw html</div>\n\n[^1]: The footnote text.\n";

fn open(fx: &Fx, file: &str, view: ViewMode) -> Harness<'static, Slot> {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let p = fx.notes().join(file);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(view));
    }
    settle(&mut h);
    h
}

fn write(fx: &Fx, name: &str, text: &str) -> PathBuf {
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("write");
    p
}

fn prev<'a>(
    h: &'a mut Harness<'static, Slot>,
) -> &'a mut iron_sheets::preview::markdown::MarkdownPreview {
    &mut h.state_mut().app().state.ui.md_preview
}

fn click(h: &mut Harness<'static, Slot>, pos: egui::Pos2, mods: Modifiers) {
    h.event(Event::PointerMoved(pos));
    h.step();
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: mods,
    });
    h.step();
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: mods,
    });
    settle(h);
}

fn find_hit(h: &mut Harness<'static, Slot>, prefix: &str) -> egui::Rect {
    prev(h)
        .hits
        .iter()
        .find(|(_, l)| l.starts_with(prefix))
        .map(|(r, _)| *r)
        .unwrap_or_else(|| panic!("no hit {prefix}: {:?}", prev(h).hits))
}

fn wait_idle(h: &mut Harness<'static, Slot>) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        h.step();
        if prev(h).unlaid == 0 && prev(h).parse_count > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(h);
}

#[test]
fn showcase_renders_all_block_kinds() {
    let fx = Fx::new();
    write(&fx, "Showcase.md", SHOWCASE);
    let mut h = open(&fx, "Showcase.md", ViewMode::Preview);
    wait_idle(&mut h);
    for _ in 0..200 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        if cfg!(not(feature = "typst")) || prev(&mut h).textures_painted >= 2 {
            break;
        }
    }
    let p = shot(&mut h, "md-showcase-top");
    eprintln!("screenshot: {}", p.display());
    assert!(prev(&mut h).laid_total > 10);
    assert!(
        prev(&mut h)
            .hits
            .iter()
            .any(|(_, l)| l.starts_with("link:"))
    );
    h.event(Event::PointerMoved(pos2(600.0, 400.0)));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -700.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    for _ in 0..30 {
        h.step();
    }
    let p = shot(&mut h, "md-showcase-bottom");
    eprintln!("screenshot: {}", p.display());
}

#[test]
fn task_checkbox_toggles_text() {
    let fx = Fx::new();
    let mut h = open(&fx, "Welcome.md", ViewMode::Preview);
    let r = find_hit(&mut h, "task:");
    click(&mut h, r.center(), Modifiers::NONE);
    let path = fx.notes().join("Welcome.md");
    let text = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&path)
        .expect("doc")
        .text
        .clone();
    assert!(text.contains("- [x] task one"), "{text}");
    shot(&mut h, "md-task-toggled");
}

#[test]
fn wiki_link_click_opens_target() {
    let fx = Fx::new();
    let mut h = open(&fx, "Welcome.md", ViewMode::Preview);
    let r = find_hit(&mut h, "link:Ideas");
    click(&mut h, r.center(), Modifiers::NONE);
    let st = &h.state_mut().app().state;
    assert_eq!(
        st.tabs.active_path(),
        Some(fx.notes().join("Ideas.md").as_path())
    );
}

fn long_note(n: usize) -> String {
    let mut s = String::new();
    for i in 0..n {
        s.push_str(&format!("## Section {i}\n\nParagraph number {i} with some text to wrap around the pane a few times, **bold**, `code` and a [link](https://example.org/{i}). More words follow here to make it longer and longer.\n\n"));
    }
    s
}

#[test]
fn sync_scroll_both_directions() {
    let fx = Fx::new();
    write(&fx, "Long.md", &long_note(150));
    let mut h = open(&fx, "Long.md", ViewMode::Split);
    wait_idle(&mut h);
    let off = |h: &mut Harness<'static, Slot>| {
        let t = h.state_mut().app().state.tabs.active_tab().expect("tab");
        (
            t.editor_scroll.offset,
            t.preview_scroll.offset,
            t.preview_scroll.content_h,
        )
    };
    let (e0, p0, ch) = off(&mut h);
    assert!(ch > 3000.0, "content height {ch}");
    assert!(e0 < 1.0 && p0 < 1.0);
    h.event(Event::PointerMoved(pos2(480.0, 400.0)));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -1500.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    for _ in 0..40 {
        h.step();
    }
    let (e1, p1, _) = off(&mut h);
    eprintln!("after editor wheel: editor {e1} preview {p1}");
    assert!(e1 > 500.0 && p1 > 200.0, "editor {e1} preview {p1}");
    h.event(Event::PointerMoved(pos2(950.0, 400.0)));
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 800.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    for _ in 0..40 {
        h.step();
    }
    let (e2, p2, _) = off(&mut h);
    eprintln!("after preview wheel: editor {e2} preview {p2}");
    assert!(
        p2 < p1 - 200.0 && e2 < e1 - 200.0,
        "editor {e2} preview {p2}"
    );
    shot(&mut h, "md-sync-split");
}

#[cfg(feature = "typst")]
#[test]
fn math_renders_an_image() {
    let fx = Fx::new();
    write(
        &fx,
        "TypMath.md",
        "# Math\n\nInline $a^2 + b^2 = c^2$ and\n\n$$ integral_0^1 x dif x $$\n",
    );
    let mut h = open(&fx, "TypMath.md", ViewMode::Preview);
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(30) && prev(&mut h).textures_painted < 2 {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    settle(&mut h);
    let n = prev(&mut h).textures_painted;
    let p = shot(&mut h, "md-math");
    eprintln!("screenshot: {} textures {n}", p.display());
    assert!(n >= 2, "inline and display formula painted, got {n}");
}

#[cfg(not(feature = "typst"))]
#[test]
fn math_shows_as_code_without_typst() {
    let fx = Fx::new();
    let mut h = open(&fx, "Math.md", ViewMode::Preview);
    wait_idle(&mut h);
    assert_eq!(prev(&mut h).textures_painted, 0);
    let p = shot(&mut h, "md-math-nofeature");
    eprintln!("screenshot: {}", p.display());
}

#[test]
fn edit_relayouts_only_changed_blocks() {
    let fx = Fx::new();
    let p = write(&fx, "Long.md", &long_note(300));
    let mut h = open(&fx, "Long.md", ViewMode::Preview);
    wait_idle(&mut h);
    assert_eq!(prev(&mut h).unlaid, 0);
    let before = prev(&mut h).parse_count;
    let at = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&p)
        .expect("doc")
        .text
        .find("Paragraph number 2 ")
        .expect("pos");
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: p,
        range: at..at,
        insert: "Z".into(),
        select: None,
    });
    let l0 = prev(&mut h).laid_total;
    h.step();
    h.step();
    for _ in 0..200 {
        if prev(&mut h).parse_count > before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    h.step();
    let (laid, parses) = (
        prev(&mut h).laid_total - l0,
        prev(&mut h).parse_count - before,
    );
    eprintln!("blocks laid out after one-char edit: {laid}, parses {parses}");
    assert!(parses >= 1);
    assert!((1..=3).contains(&laid), "laid {laid}");
    settle(&mut h);
    let at2 = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&fx.notes().join("Long.md"))
        .expect("doc")
        .text
        .find("Paragraph number 3 ")
        .expect("pos");
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: fx.notes().join("Long.md"),
        range: at2..at2,
        insert: "Y".into(),
        select: None,
    });
    let l0 = prev(&mut h).laid_total;
    let parses_before = prev(&mut h).parse_count;
    h.step();
    h.step();
    for _ in 0..200 {
        if prev(&mut h).parse_count > parses_before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    let laid = prev(&mut h).laid_total - l0;
    eprintln!("second edit, laid in frame: {laid}");
    assert!(laid <= 3, "laid {laid}");
}

#[test]
fn a_burst_of_edits_lands_as_one_parse() {
    let fx = Fx::new();
    let p = write(&fx, "Long.md", &long_note(300));
    let mut h = open(&fx, "Long.md", ViewMode::Preview);
    wait_idle(&mut h);
    let before = prev(&mut h).parse_count;
    let t0 = Instant::now();
    for k in 0..3 {
        let at = h
            .state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .expect("doc")
            .text
            .find("Paragraph number 2 ")
            .expect("pos");
        h.state_mut().app().state.commands.push(Command::ApplyEdit {
            path: p.clone(),
            range: at..at,
            insert: format!("{k}"),
            select: None,
        });
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    let burst = t0.elapsed();
    let during = prev(&mut h).parse_count - before;
    while prev(&mut h).parse_count == before + during && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    settle(&mut h);
    let parses = prev(&mut h).parse_count - before;
    eprintln!("burst of 3 edits in {burst:?}: {during} parses during it, {parses} in all");
    assert!(parses >= 1, "the last edit reaches the preview");
    if burst < Duration::from_millis(120) {
        assert_eq!((during, parses), (0, 1), "one parse, after the burst");
    }
}

#[test]
fn perf_2000_blocks() {
    let fx = Fx::new();
    let mut s = String::new();
    for i in 0..600 {
        s.push_str(&format!("## Heading {i}\n\nParagraph {i}: Lorem ipsum dolor sit amet, **consectetur** adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua, [[Ideas]] and `code` ut enim ad minim veniam quis nostrud exercitation ullamco.\n\n- item one {i}\n- item two\n\n```rust\nlet x = {i};\n```\n\n> quote number {i} with a little more text to make the block longer than a line of text\n\n"));
    }
    eprintln!("note size: {} bytes", s.len());
    assert!(s.len() > 200 * 1024);
    let p = write(&fx, "Big.md", &s);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    let mut first = Duration::ZERO;
    let t = Instant::now();
    let mut n = 0;
    while t.elapsed() < Duration::from_secs(20) {
        let f = Instant::now();
        h.step();
        let d = f.elapsed();
        if prev(&mut h).laid_this_frame > 0 && first == Duration::ZERO {
            first = d;
            break;
        }
        n += 1;
        std::thread::sleep(Duration::from_millis(2));
    }
    let blocks = h.state_mut().app().state.ui.md_preview.laid_total;
    eprintln!(
        "first preview frame with content: {first:?} (after {n} empty frames, {blocks} blocks laid)"
    );
    wait_idle(&mut h);
    let parse = h
        .state_mut()
        .app()
        .state
        .perf
        .timers
        .get("md.parse")
        .map(|t| t.last_ms);
    eprintln!("md.parse last_ms {parse:?}");
    let mut idle = Vec::new();
    for _ in 0..30 {
        let f = Instant::now();
        h.step();
        idle.push(f.elapsed());
    }
    idle.sort();
    eprintln!(
        "idle frame median {:?} max {:?}",
        idle[idle.len() / 2],
        idle[idle.len() - 1]
    );
    let mut edit = Vec::new();
    for k in 0..10 {
        let at = h
            .state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .expect("doc")
            .text
            .find("Paragraph 3:")
            .expect("pos");
        h.state_mut().app().state.commands.push(Command::ApplyEdit {
            path: p.clone(),
            range: at..at,
            insert: format!("{k}"),
            select: None,
        });
        let before = prev(&mut h).parse_count;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) {
            let f = Instant::now();
            h.step();
            let d = f.elapsed();
            if prev(&mut h).parse_count > before {
                edit.push(d);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        settle(&mut h);
    }
    edit.sort();
    let st = &h.state_mut().app().state;
    let (pl, ll) = (
        st.perf.timers.get("md.parse").map(|t| t.last_ms),
        st.perf.timers.get("md.layout").map(|t| t.last_ms),
    );
    eprintln!(
        "edit frame median {:?} max {:?}; md.parse last {pl:?} ms, md.layout last {ll:?} ms",
        edit[edit.len() / 2],
        edit[edit.len() - 1]
    );
}

#[cfg(feature = "typst")]
#[test]
fn inline_math_sits_on_its_own_row_at_fractional_scale() {
    let w = "AWEIhufdbpsiöaeuzfhbgv<oawze ";
    let text = format!(
        "# T\n\nPRENIS {}\n{}[xy](https://e.org)$M = sigma$\n{}\n",
        w.repeat(3),
        w.repeat(2),
        w.repeat(4)
    );
    for (ppp, font) in [
        (1.0, 15.0),
        (1.25, 18.0),
        (1.5, 22.0),
        (1.75, 24.0),
        (1.33, 20.0),
    ] {
        let fx = Fx::new();
        write(&fx, "Wrap.md", &text);
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.preview_font_size = font;
        let mut h = Harness::builder()
            .with_size(vec2(900.0, 700.0))
            .with_pixels_per_point(ppp)
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, slot: &mut Slot| {
                    if slot.app.is_none() {
                        if let Some(o) = slot.opts.take() {
                            slot.app = Some(iron_sheets::App::new(ui.ctx(), o));
                        }
                    }
                    if let Some(a) = slot.app.as_mut() {
                        a.frame(ui);
                    }
                },
                Slot {
                    opts: Some(o),
                    app: None,
                },
            );
        settle(&mut h);
        {
            let st = &mut h.state_mut().app().state;
            st.commands.push(Command::OpenPath {
                path: fx.notes().join("Wrap.md"),
                new_tab: true,
                line: None,
            });
            st.commands.push(Command::SetViewMode(ViewMode::Preview));
        }
        settle(&mut h);
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(30) && prev(&mut h).textures_painted < 1 {
            h.step();
            std::thread::sleep(Duration::from_millis(20));
        }
        settle(&mut h);
        let hits = prev(&mut h).hits.clone();
        let slot = hits
            .iter()
            .find(|(_, l)| l == "slot")
            .map(|(r, _)| *r)
            .expect("math painted");
        let row = hits
            .iter()
            .find(|(_, l)| l.starts_with("link:"))
            .map(|(r, _)| *r)
            .expect("link");
        if ppp == 1.5 {
            shot(&mut h, "md-math-wrap-ppp1.5");
        }
        let cy = slot.center().y;
        assert!(
            row.min.y <= cy && cy <= row.max.y,
            "ppp {ppp} font {font}: math centre {cy} outside the row {row:?} of the text before it"
        );
    }
}

#[test]
fn kbd_renders_as_keycaps() {
    let fx = Fx::new();
    write(
        &fx,
        "Keys.md",
        "# Press <kbd>Ctrl</kbd>+<kbd>C</kbd> now\n\nCopy with <kbd>Ctrl</kbd>+<kbd>C</kbd> and paste with <kbd>Ctrl</kbd>+<kbd>V</kbd>, then go on.\n",
    );
    let mut h = open(&fx, "Keys.md", ViewMode::Preview);
    wait_idle(&mut h);
    let p = shot(&mut h, "md-kbd");
    eprintln!("screenshot: {}", p.display());
    let keys = prev(&mut h).hits.iter().filter(|(_, l)| l == "kbd").count();
    assert_eq!(keys, 6, "one box per <kbd>");
}

fn drag(h: &mut Harness<'static, Slot>, from: egui::Pos2, to: egui::Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(h);
}

fn copies(h: &mut Harness<'static, Slot>) -> Vec<String> {
    h.event(Event::Copy);
    h.step();
    h.output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

fn block_rects(h: &mut Harness<'static, Slot>, i: usize) -> Vec<egui::Rect> {
    let mut v: Vec<egui::Rect> = prev(h)
        .block_rects
        .iter()
        .filter(|(k, _)| *k == i)
        .map(|(_, r)| *r)
        .collect();
    v.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
    v
}

#[test]
fn two_preview_leaves_keep_their_own_selection() {
    let fx = Fx::new();
    write(&fx, "LeafA.md", "Alpha words in the left note\n");
    write(&fx, "LeafB.md", "Beta words in the right note\n");
    let mut h = open(&fx, "LeafA.md", ViewMode::Preview);
    let a = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: fx.notes().join("LeafB.md"),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    h.state_mut().app().state.ui.dock.split_off(a);
    settle(&mut h);
    let rects = block_rects(&mut h, 0);
    assert_eq!(rects.len(), 2, "both leaves paint their note: {rects:?}");
    let mut firsts = Vec::new();
    for order in [[0, 1], [1, 0]] {
        for k in order {
            let r = rects[k];
            drag(
                &mut h,
                pos2(r.min.x + 1.0, r.center().y),
                pos2(r.min.x + 60.0, r.center().y),
            );
        }
        if order[0] == 0 {
            shot(&mut h, "preview_two_selections");
        }
        let got = copies(&mut h);
        assert_eq!(got.len(), 1, "only the leaf pressed last copies: {got:?}");
        firsts.push(got[0].split(' ').next().unwrap_or_default().to_string());
    }
    firsts.sort();
    assert_eq!(
        firsts,
        ["Alpha", "Beta"],
        "each copy follows the leaf pressed last"
    );
}

#[test]
fn a_drag_in_a_scrolled_code_block_selects_the_visible_chars() {
    let fx = Fx::new();
    let line: String = (0..200).map(|k| format!("|{k:03}")).collect();
    write(
        &fx,
        "Wide.md",
        &format!(
            "```\n{line}\n{line}\n```\n\n| {} |\n|{}\n| {} |\n",
            (0..60)
                .map(|k| format!("c{k:02}"))
                .collect::<Vec<_>>()
                .join(" | "),
            "---|".repeat(60),
            (0..60)
                .map(|k| format!("v{k:02}"))
                .collect::<Vec<_>>()
                .join(" | ")
        ),
    );
    let mut h = open(&fx, "Wide.md", ViewMode::Preview);
    wait_idle(&mut h);
    let wheel = |h: &mut Harness<'static, Slot>, at: egui::Pos2| {
        h.event(Event::PointerMoved(at));
        h.step();
        for _ in 0..6 {
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(-4000.0, 0.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
                source: egui::MouseWheelSource::Unknown,
            });
            h.step();
        }
        settle(h);
    };
    let code = block_rects(&mut h, 0)[0];
    wheel(&mut h, code.center());
    let table = block_rects(&mut h, 1)[0];
    wheel(&mut h, table.center());
    let y = code.min.y + 16.0;
    drag(
        &mut h,
        pos2(code.min.x + 14.0, y),
        pos2(code.min.x + 140.0, y),
    );
    shot(&mut h, "preview_hscroll_select");
    let got = copies(&mut h);
    let text = got.first().expect("copy");
    let first: u32 = text
        .split('|')
        .find_map(|s| s.get(..3).and_then(|n| n.parse().ok()))
        .unwrap_or_else(|| panic!("no number in {text:?}"));
    assert!(
        first > 150,
        "the scrolled-to end is selected, not the start: {text:?}"
    );
    let ty = table.max.y - 12.0;
    drag(
        &mut h,
        pos2(table.min.x + 4.0, ty),
        pos2(table.min.x + 200.0, ty),
    );
    let got = copies(&mut h);
    let text = got.first().expect("copy");
    assert!(
        text.contains("v4") || text.contains("v5"),
        "the scrolled-to cells are selected: {text:?}"
    );
}

#[test]
fn preview_follows_edits_in_several_sections_of_a_big_note() {
    let fx = Fx::new();
    let mut text = String::new();
    let mut n = 0;
    while text.len() < 100 * 1024 {
        text.push_str(&format!(
            "# Section {n}\n\nParagraph {n} with **bold** words and a [[Link {n}]].\n\n- item {n}\n- [ ] task {n}\n\n```rust\nlet x = {n};\n```\n\n> quote {n}\n\n"
        ));
        n += 1;
    }
    let p = write(&fx, "Big.md", &text);
    let mut h = open(&fx, "Big.md", ViewMode::Split);
    wait_idle(&mut h);
    let edits = [
        (0, "alpha"),
        (n / 2, "beta"),
        (n - 2, "gamma"),
        (1, "delta"),
    ];
    for (k, word) in edits {
        let st = &mut h.state_mut().app().state;
        let doc = st.docs.get_mut(&p).expect("doc");
        let at = doc
            .text
            .find(&format!("Paragraph {k} with"))
            .expect("paragraph")
            + "Paragraph".len();
        assert!(doc.apply_edit(at..at, &format!(" {word}")));
        for _ in 0..3 {
            h.step();
        }
    }
    let t = Instant::now();
    let (version, want) = loop {
        h.step();
        let st = &h.state_mut().app().state;
        let d = st.docs.get(&p).expect("doc");
        let (v, text) = (d.version, d.text.clone());
        if prev(&mut h).parsed(&p).is_some_and(|(pv, _)| pv == v)
            || t.elapsed() > Duration::from_secs(10)
        {
            break (v, iron_sheets::md::parse(&text));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let (pv, got) = prev(&mut h).parsed(&p).expect("parsed");
    assert_eq!(pv, version, "the last edit reached the preview");
    assert!(
        *got == want,
        "the preview's blocks equal a whole-note parse"
    );
    for (k, word) in edits {
        let shown = got.blocks.iter().any(|b| {
            matches!(&b.kind, iron_sheets::md::BlockKind::Paragraph(i) if i.text.starts_with(&format!("Paragraph {word} {k} with")))
        });
        assert!(shown, "section {k} shows {word}");
    }
    settle(&mut h);
    shot(&mut h, "preview_section_parse");
}

#[test]
fn two_leaves_on_one_note_keep_their_own_code_scroll() {
    let fx = Fx::new();
    let line: String = (0..200).map(|k| format!("|{k:03}")).collect();
    let wide = write(&fx, "Wide.md", &format!("```\n{line}\n{line}\n```\n"));
    write(&fx, "Other.md", "Other\n");
    let mut h = open(&fx, "Wide.md", ViewMode::Preview);
    let a = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: fx.notes().join("Other.md"),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    h.state_mut().app().state.tabs.tabs[1].path = wide;
    h.state_mut().app().state.ui.dock.split_off(a);
    settle(&mut h);
    wait_idle(&mut h);
    let rects = block_rects(&mut h, 0);
    assert_eq!(rects.len(), 2, "both leaves paint the note: {rects:?}");
    let at = rects[0].center();
    h.event(Event::PointerMoved(at));
    h.step();
    for _ in 0..6 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(-4000.0, 0.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        h.step();
    }
    settle(&mut h);
    let mut firsts = Vec::new();
    for r in rects {
        let y = r.min.y + 16.0;
        drag(&mut h, pos2(r.min.x + 14.0, y), pos2(r.min.x + 140.0, y));
        let got = copies(&mut h);
        let text = got.first().expect("copy").clone();
        let first: u32 = text
            .split('|')
            .find_map(|s| s.get(..3).and_then(|n| n.parse().ok()))
            .unwrap_or_else(|| panic!("no number in {text:?}"));
        firsts.push(first);
    }
    assert!(
        firsts[0] > 150 && firsts[1] < 10,
        "the scrolled leaf selects its end, the other its start: {firsts:?}"
    );
}

#[test]
fn two_leaves_on_one_note_keep_their_own_selection_and_context_line() {
    let fx = Fx::new();
    let note = write(
        &fx,
        "Same.md",
        "First paragraph with enough words to select\n\nSecond paragraph\n",
    );
    write(&fx, "Other.md", "Other\n");
    let mut h = open(&fx, "Same.md", ViewMode::Preview);
    let a = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: fx.notes().join("Other.md"),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    let b = h.state_mut().app().state.tabs.tabs[1].id;
    h.state_mut().app().state.tabs.tabs[1].path = note.clone();
    h.state_mut().app().state.ui.dock.split_off(a);
    settle(&mut h);
    wait_idle(&mut h);
    let rects = block_rects(&mut h, 0);
    assert_eq!(rects.len(), 2, "both leaves paint the note: {rects:?}");
    let y = rects[0].min.y + 8.0;
    drag(
        &mut h,
        pos2(rects[0].min.x + 4.0, y),
        pos2(rects[0].min.x + 120.0, y),
    );
    let of = |h: &mut Harness<'static, Slot>, id| prev(h).selection_of(&note, id);
    let (sa, sb) = (of(&mut h, a).0, of(&mut h, b).0);
    assert!(sa != sb, "only the dragged leaf has a selection: {sa} {sb}");
    let at = pos2(rects[1].min.x + 10.0, rects[1].center().y);
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    let (la, lb) = (of(&mut h, a).1, of(&mut h, b).1);
    assert!(
        la.is_some() != lb.is_some(),
        "only the right-clicked leaf has a context line: {la:?} {lb:?}"
    );
    h.event(Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    settle(&mut h);
    shot(&mut h, "preview_two_leaves_selection");
}

#[cfg(feature = "mermaid")]
#[test]
fn mermaid_nodes_with_the_same_label_open_their_own_link() {
    let fx = Fx::new();
    write(&fx, "One.md", "# One\n");
    write(&fx, "Two.md", "# Two\n");
    write(
        &fx,
        "Nodes.md",
        "# D\n\n```mermaid\nflowchart LR\n  A[Go] --> B[Go]\n  click A \"One.md\"\n  click B \"Two.md\"\n```\n",
    );
    let mut h = open(&fx, "Nodes.md", ViewMode::Preview);
    for (k, want) in [(0, "One.md"), (1, "Two.md")] {
        let mut nodes = Vec::new();
        for _ in 0..800 {
            h.step();
            nodes = prev(&mut h)
                .hits
                .iter()
                .filter(|(_, l)| l == "diagram-node")
                .map(|(r, _)| *r)
                .collect();
            if nodes.len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(nodes.len(), 2, "two linked node shapes");
        nodes.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        if k == 0 {
            shot(&mut h, "mermaid_node_ids");
        }
        click(
            &mut h,
            nodes[k].left_center() + vec2(3.0, 0.0),
            Modifiers::NONE,
        );
        let active = h
            .state_mut()
            .app()
            .state
            .tabs
            .active_path()
            .map(|p| p.to_path_buf())
            .expect("active");
        assert!(active.ends_with(want), "node {k} opens {want}: {active:?}");
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: fx.notes().join("Nodes.md"),
            new_tab: false,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
        settle(&mut h);
    }
}

#[cfg(feature = "font-lilex")]
#[test]
fn long_literal_code_keeps_the_editor_font_and_paints_only_visible_lines() {
    let fx = Fx::new();
    let art = "| a -> b | c => d | ---- | <== | != | // ~~ |\n";
    write(
        &fx,
        "Long.md",
        &format!("```\n{}```\n", art.repeat(20 * 1024 / art.len())),
    );
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.editor_font = "lilex".into();
    let mut h = harness(o);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: fx.notes().join("Long.md"),
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    wait_idle(&mut h);
    shot(&mut h, "preview_long_code");
    fn walk(s: &egui::Shape, out: &mut Vec<std::sync::Arc<egui::Galley>>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.clone()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut galleys = Vec::new();
    h.output()
        .shapes
        .iter()
        .for_each(|c| walk(&c.shape, &mut galleys));
    let code: Vec<_> = galleys
        .iter()
        .filter(|g| g.job.text.contains("a -> b"))
        .collect();
    assert!(
        (10..80).contains(&code.len()),
        "one galley per visible line: {}",
        code.len()
    );
    for g in code {
        assert!(!g.job.text.contains('\n'), "{:?}", g.job.text);
        let secs: Vec<&str> = g
            .job
            .sections
            .iter()
            .map(|s| &g.job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert!(
            secs.iter().any(|s| s.ends_with('-')) && secs.iter().any(|s| s.starts_with('>')),
            "literal: split between ligature chars: {secs:?}"
        );
        assert!(
            g.job
                .sections
                .iter()
                .all(|s| s.format.font_id.family == egui::FontFamily::Name("editor".into())),
            "editor font"
        );
    }
}

#[test]
fn background_layout_waits_while_the_user_types() {
    let fx = Fx::new();
    let p = write(&fx, "Huge.md", &long_note(800));
    let mut h = open(&fx, "Huge.md", ViewMode::Split);
    assert!(
        prev(&mut h).unlaid > 0,
        "the note is still being laid out in the background"
    );
    let at = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&p)
        .expect("doc")
        .text
        .find("Paragraph number 2 ")
        .expect("pos");
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: p,
        range: at..at,
        insert: "Z".into(),
        select: None,
    });
    h.step();
    let l1 = prev(&mut h).laid_total;
    h.step();
    assert_eq!(
        prev(&mut h).laid_total,
        l1,
        "no background layout right after an edit"
    );
    std::thread::sleep(Duration::from_millis(220));
    h.step();
    assert!(
        prev(&mut h).laid_total > l1,
        "the background layout resumes once the user pauses"
    );
}
fn wait_for(
    h: &mut Harness<'static, Slot>,
    what: &str,
    mut done: impl FnMut(&mut Harness<'static, Slot>) -> bool,
) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(12) {
        h.step();
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn a_change_on_disk_reaches_the_open_note_through_the_watcher_without_a_sync_read() {
    let fx = Fx::new();
    let p = write(&fx, "Ext.md", "alpha\nbeta\n");
    let mut h = open(&fx, "Ext.md", ViewMode::Split);
    let sync = h.state_mut().app().state.docs.sync_loads;
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, "alpha\nbeta\nfrom [[Disk]]\n").expect("rewrite");
    wait_for(&mut h, "the watcher reload", |h| {
        h.state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .is_some_and(|d| d.text == "alpha\nbeta\nfrom [[Disk]]\n")
    });
    assert_eq!(
        h.state_mut().app().state.docs.sync_loads,
        sync,
        "the reload read on the background thread"
    );
    assert!(
        prev(&mut h)
            .hits
            .iter()
            .any(|(_, l)| l.starts_with("link:Disk")),
        "the preview shows the reloaded note: {:?}",
        prev(&mut h).hits
    );
}

#[test]
fn an_edit_made_while_a_change_on_disk_is_read_is_kept() {
    let fx = Fx::new();
    let p = write(&fx, "Kept.md", "alpha\nbeta\n");
    let mut h = open(&fx, "Kept.md", ViewMode::Split);
    h.state_mut()
        .app()
        .state
        .docs
        .prefetch
        .set_open_paused(true);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, "alpha\nbeta\nfrom disk\n").expect("rewrite");
    wait_for(&mut h, "the change is noticed", |h| {
        h.state_mut().app().state.docs.reloading() > 0
    });
    h.state_mut().app().state.commands.push(Command::ApplyEdit {
        path: p.clone(),
        range: 0..0,
        insert: "mine ".into(),
        select: None,
    });
    wait_for(&mut h, "the change-on-disk flag", |h| {
        h.state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .is_some_and(|d| d.external_change)
    });
    let st = &mut h.state_mut().app().state;
    let d = st.docs.get(&p).expect("doc");
    assert_eq!(d.text, "mine alpha\nbeta\n", "the user's edit is kept");
    assert!(d.is_dirty());
}

#[test]
fn callouts_have_colours_fold_and_italic_slants() {
    let fx = Fx::new();
    let kinds = [
        "note", "abstract", "info", "todo", "tip", "success", "question", "warning", "failure",
        "danger", "bug", "example", "quote",
    ];
    let mut text = String::from(
        "Plain *italic* and **bold *both***.\n\n> [!faq]- Closed\n> hidden one\n>\n> hidden two\n\n> [!info]+ Open\n> shown\n\n",
    );
    for k in kinds {
        text.push_str(&format!("> [!{k}]\n> Body of {k}\n\n"));
    }
    write(&fx, "Callouts.md", &text);
    let mut h = open(&fx, "Callouts.md", ViewMode::Preview);
    laid(&mut h);
    shot(&mut h, "callouts_preview");
    let rects = prev(&mut h).block_rects.clone();
    let n = rects.iter().map(|r| r.0).max().unwrap_or(0);
    let height = |rects: &[(usize, egui::Rect)], i: usize| {
        rects.iter().find(|r| r.0 == i).map(|r| r.1.height())
    };
    let closed = 1;
    assert_eq!(height(&rects, closed + 1), Some(0.0), "the folded body takes no room");
    let title = rects.iter().find(|r| r.0 == closed).map(|r| r.1).expect("closed callout");
    click(&mut h, title.left_top() + vec2(30.0, 8.0), Modifiers::NONE);
    laid(&mut h);
    shot(&mut h, "callouts_preview_unfolded");
    let rects = prev(&mut h).block_rects.clone();
    assert!(height(&rects, closed + 1).is_some_and(|y| y > 0.0), "unfolded: {rects:?}");
    assert!(n > 2, "later blocks still paint");
}

fn laid(h: &mut Harness<'static, Slot>) {
    let t = Instant::now();
    settle(h);
    while t.elapsed() < Duration::from_secs(5)
        && (prev(h).block_rects.is_empty() || prev(h).unlaid > 0)
    {
        h.step();
    }
    settle(h);
}
