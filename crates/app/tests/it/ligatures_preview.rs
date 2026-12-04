#![cfg_attr(
    not(any(feature = "typst", feature = "font-lilex")),
    allow(dead_code, unused_imports)
)]
use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use iron_sheets::command::Command;
#[cfg(feature = "font-lilex")]
use iron_sheets::settings;
use iron_sheets::settings::{ITEMS, Section};
use iron_sheets_core::config::ViewMode;

type H = Harness<'static, Slot>;

const NOTE: &str = "a -> b => c != d <=> e <= f >= g\n\nspan `x -> y` end and **`p => q`**\n\n```\nf -> g\n```\n\n[a->b](https://x.test/a->b) and https://x.test/p->q\n";

fn setup(lilex: bool) -> (Fx, H) {
    let fx = Fx::new();
    let p = fx.notes().join("LigP.md");
    std::fs::write(&p, NOTE).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    if lilex {
        o.config.editor_font = "lilex".into();
    }
    let mut h = harness_dt(o, 0.05);
    {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
        st.commands.push(Command::SetViewMode(ViewMode::Preview));
    }
    settle(&mut h);
    settle(&mut h);
    (fx, h)
}

fn texts(s: &egui::Shape, out: &mut String) {
    match s {
        egui::Shape::Text(t) => {
            out.push_str(t.galley.text());
            out.push('\n');
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
        _ => {}
    }
}

fn shown(h: &mut H) -> String {
    let mut out = String::new();
    h.output()
        .shapes
        .iter()
        .for_each(|c| texts(&c.shape, &mut out));
    out
}

#[cfg(feature = "font-lilex")]
fn sections(h: &mut H) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => {
                out.extend(t.galley.job.sections.iter().map(|x| {
                    t.galley.job.text[x.byte_range.start.0..x.byte_range.end.0].to_string()
                }))
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output()
        .shapes
        .iter()
        .for_each(|c| walk(&c.shape, &mut out));
    out
}

#[cfg(feature = "font-lilex")]
fn config(h: &mut H, f: impl FnOnce(&mut iron_sheets_core::config::AppConfig)) {
    let st = &mut h.state_mut().app().state;
    f(&mut st.config);
    settings::apply(st, false);
    settle(h);
}

fn block_rect(h: &mut H, i: usize) -> egui::Rect {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .block_rects
        .iter()
        .find(|(k, _)| *k == i)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("block {i} not painted"))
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
}

fn copied(h: &mut H) -> Option<String> {
    h.event(Event::Copy);
    h.step();
    h.output()
        .platform_output
        .commands
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
}

#[cfg(feature = "font-lilex")]
fn ligature_sections(h: &mut H) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => {
                for x in &t.galley.job.sections {
                    if matches!(
                        &x.format.font_id.family,
                        egui::FontFamily::Name(n) if n.starts_with("ligature")
                    ) {
                        out.push(
                            t.galley.job.text[x.byte_range.start.0..x.byte_range.end.0].to_string(),
                        );
                    }
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output()
        .shapes
        .iter()
        .for_each(|c| walk(&c.shape, &mut out));
    out
}

#[cfg(feature = "typst")]
#[test]
fn prose_shows_glyphs_and_the_rest_stays_as_typed() {
    let (_fx, mut h) = setup(false);
    let t = shown(&mut h);
    #[cfg(feature = "font-lilex")]
    {
        assert!(t.contains("a -> b => c != d <=> e <= f >= g"), "{t}");
        let ligs = ligature_sections(&mut h);
        assert_eq!(ligs, ["->", "=>", "!=", "<=>", "<=", ">="]);
    }
    #[cfg(not(feature = "font-lilex"))]
    assert!(t.contains("a → b ⇒ c ≠ d ⇔ e ≤ f ≥ g"), "{t}");
    assert!(
        t.contains("x -> y") && t.contains("p => q"),
        "code spans stay as typed: {t}"
    );
    assert!(t.contains("f -> g"), "code blocks stay as typed: {t}");
    assert!(
        t.contains("a->b") && t.contains("https://x.test/p->q"),
        "links and URLs stay as typed: {t}"
    );
    shot(&mut h, "ligp_on");
}

#[cfg(feature = "typst")]
#[test]
fn copying_a_preview_selection_gives_the_typed_characters() {
    let (_fx, mut h) = setup(false);
    let r = block_rect(&mut h, 0);
    drag(
        &mut h,
        pos2(r.min.x + 1.0, r.center().y),
        pos2(r.max.x - 1.0, r.center().y),
    );
    let t = copied(&mut h).expect("copy output");
    assert!(t.starts_with("a -> b => c != d <=> e <= f >= g"), "{t:?}");
    assert!(!t.contains('→'), "{t:?}");
}

#[test]
#[cfg(feature = "font-lilex")]
fn module_off_or_preview_option_off_shows_no_glyph() {
    let (_fx, mut h) = setup(true);
    assert_eq!(
        ligature_sections(&mut h),
        ["->", "=>", "!=", "<=>", "<=", ">="]
    );
    config(&mut h, |c| c.ligatures_in_preview = false);
    let t = shown(&mut h);
    assert!(
        t.contains("a -> b => c != d <=> e <= f >= g") && ligature_sections(&mut h).is_empty(),
        "{t}"
    );
    shot(&mut h, "ligp_off");
    config(&mut h, |c| c.ligatures_in_preview = true);
    assert!(!ligature_sections(&mut h).is_empty());
    config(&mut h, |c| c.module_ligatures = false);
    let t = shown(&mut h);
    assert!(
        t.contains("a -> b") && ligature_sections(&mut h).is_empty(),
        "{t}"
    );
    let th = &h.state_mut().app().state.ui.theme;
    assert!(
        th.editor.font_ligates
            && !th.editor.ligatures
            && th.preview.ligatures == iron_sheets::theme::PreviewLigatureMode::Off
    );
    config(&mut h, |c| c.module_ligatures = true);
    assert!(!ligature_sections(&mut h).is_empty());
}

#[test]
#[cfg(feature = "font-lilex")]
fn lilex_preview_font_ligates_natively_and_splits_when_off() {
    let (_fx, mut h) = setup(false);
    config(&mut h, |c| c.preview_font = "lilex".into());
    assert_eq!(
        h.state_mut().app().state.ui.theme.preview.ligatures,
        iron_sheets::theme::PreviewLigatureMode::Native
    );
    assert!(ligature_sections(&mut h).is_empty());
    shot(&mut h, "ligp_lilex_preview");
    config(&mut h, |c| c.ligatures_in_preview = false);
    assert!(h.state_mut().app().state.ui.theme.preview.split_prose);
    let s = sections(&mut h);
    assert!(
        s.iter().any(|x| x.ends_with('-') && x.len() > 1)
            && s.iter().any(|x| x.starts_with('>') && x.len() > 1),
        "prose ligatures split when off: {s:?}"
    );
}

#[test]
#[cfg(feature = "font-lilex")]
fn preview_code_uses_the_editor_font_and_ligates_as_the_editor_does() {
    let (_fx, mut h) = setup(true);
    let fam = |h: &mut H| {
        h.state_mut()
            .app()
            .state
            .ui
            .theme
            .preview
            .code_family
            .clone()
    };
    let split = |h: &mut H, a: char| {
        let s = sections(h);
        s.iter().any(|x| x.ends_with(a) && x.len() > 1)
            && s.iter().any(|x| x.starts_with('>') && x.len() > 1)
    };
    assert_eq!(
        fam(&mut h),
        egui::FontFamily::Name("editor".into()),
        "code is drawn in the editor font, as in the source"
    );
    assert!(
        split(&mut h, '-') && split(&mut h, '='),
        "default: code stays literal"
    );
    config(&mut h, |c| c.ligatures_in_preview = false);
    assert!(split(&mut h, '-'));
    config(&mut h, |c| c.module_ligatures = false);
    assert!(split(&mut h, '-'), "module off: code stays literal");
    assert_eq!(fam(&mut h), egui::FontFamily::Name("editor".into()));
    config(&mut h, |c| c.module_ligatures = true);
    shot(&mut h, "ligp_code_split");
    config(&mut h, |c| c.ligatures_in_code = true);
    let s = sections(&mut h);
    assert!(
        s.iter().any(|x| x == "p => q")
            && s.iter().any(|x| x == "x -> y")
            && s.iter().any(|x| x.contains("f -> g")),
        "in code on: whole sections, the font ligates: {s:?}"
    );
    shot(&mut h, "ligp_code_font");
    config(&mut h, |c| c.module_ligatures = false);
    let t = shown(&mut h);
    assert!(t.contains("x -> y") && t.contains("f -> g"), "{t}");
}

#[test]
fn the_module_and_its_options_sit_together_in_the_modules_section() {
    let labels: Vec<&str> = ITEMS
        .iter()
        .filter(|i| i.label.trim_start().starts_with("Ligatures"))
        .map(|i| i.label.trim())
        .collect();
    assert_eq!(
        labels,
        ["Ligatures", "Ligatures in code", "Ligatures in preview"]
    );
    assert!(
        ITEMS
            .iter()
            .filter(|i| i.label.contains("Ligatures"))
            .all(|i| i.section == Section::Extensions)
    );
}
