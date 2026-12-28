use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::collections::HashMap;

type H = Harness<'static, Slot>;
type Colours = HashMap<[u8; 4], usize>;

fn open(fx: &Fx, theme: ThemePref, view: ViewMode, text: &str) -> H {
    let path = fx.notes().join("Marks.md");
    std::fs::write(&path, text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = theme;
    let mut h = harness_dt(o, 0.05);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path,
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    settle(&mut h);
    settle(&mut h);
    h
}

fn colours(h: &mut H, name: &str) -> Colours {
    let img = image::open(shot(h, name)).expect("shot").to_rgba8();
    let mut out = Colours::new();
    for p in img.pixels() {
        *out.entry(p.0).or_default() += 1;
    }
    out
}

fn select(h: &mut H, view: ViewMode, len: usize) {
    if view == ViewMode::Live {
        let st = &mut h.state_mut().app().state;
        st.tabs.active_tab_mut().expect("tab").pending_cursor = Some(0..len);
        settle(h);
        return;
    }
    let r = h.state_mut().app().state.ui.md_preview.block_rects[0].1;
    let at = |x: f32| egui::pos2(r.min.x + x, r.center().y);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(at(1.0)));
    h.step();
    h.event(button(at(1.0), true));
    h.step();
    for x in [60.0, 120.0, 220.0] {
        h.event(egui::Event::PointerMoved(at(x)));
        h.step();
    }
    h.event(button(at(220.0), false));
    h.step();
    h.event(egui::Event::Copy);
    h.step();
    let copied = h.output().platform_output.commands.iter().any(|c| {
        matches!(c, egui::OutputCommand::CopyText(t) if t.contains("abcdefghijklmnopqrstuvwxyz"))
    });
    assert!(copied, "the drag selects the code");
}

#[test]
fn marks_show_over_inline_code() {
    let word = "abcdefghijklmnopqrstuvwxyz";
    let code = format!("`{word}`\n\nend\n");
    for theme in [ThemePref::Dark, ThemePref::Light] {
        for view in [ViewMode::Preview, ViewMode::Live] {
            let case = format!("{theme:?}-{view:?}");
            let fx = Fx::new();
            let without = colours(&mut open(&fx, theme, view, "\n\nend\n"), "code-marks-none");
            let mut h = open(&fx, theme, view, &code);
            let plain = colours(&mut h, &format!("code-marks-plain-{case}"));
            let (bg, n) = plain
                .iter()
                .filter(|(c, _)| !without.contains_key(*c))
                .max_by_key(|x| x.1)
                .map(|(c, n)| (*c, *n))
                .expect("a code background");
            assert!(n > 1000, "{case}: {bg:?} {n}");
            let left = |c: Colours| c.get(&bg).copied().unwrap_or(0) as f32 / n as f32;

            select(&mut h, view, code.len());
            let selected = left(colours(&mut h, &format!("code-marks-select-{case}")));

            let mut h = open(&fx, theme, view, &code);
            h.state_mut().app().state.find_request = true;
            settle(&mut h);
            h.get_by_label("Find in note").type_text(word);
            settle(&mut h);
            let found = left(colours(&mut h, &format!("code-marks-find-{case}")));

            let marked = format!("=={}==\n\nend\n", &code[..word.len() + 2]);
            let mut h = open(&fx, theme, view, &marked);
            let marked = left(colours(&mut h, &format!("code-marks-highlight-{case}")));
            assert!(
                selected < 0.3 && found < 0.3 && marked < 0.3,
                "{case}: code background left with a selection {selected}, a find mark {found}, a highlight {marked}"
            );
        }
    }
}
