use crate::common::*;
use egui::{Event, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::applink::AppLink;
use iron_sheets_core::config::ViewMode;
use std::path::{Path, PathBuf};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn click_pos(h: &mut H, pos: egui::Pos2, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
        h.step();
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    settle(h);
}

const TEXT: &str = "# Plan\n\none\ntwo\nthree\nfour\n";

fn produced(fx: &Fx) -> (PathBuf, Vec<(String, Option<usize>)>) {
    let dir = fx.notes().join("Sub dir");
    std::fs::create_dir_all(&dir).expect("dir");
    let target = dir.join("Plan (v2) ü.md");
    std::fs::write(&target, TEXT).expect("write");
    let mut l = AppLink::for_file(&[fx.notes()], &target).expect("link");
    let plain = l.to_url();
    l.line = Some(4);
    (target, vec![(plain, None), (l.to_url(), Some(4))])
}

fn landed(h: &mut H, target: &Path, line: Option<usize>, how: &str) {
    let t = st(h).tabs.active_tab().expect("tab");
    assert_eq!(t.path, target, "{how}");
    if let Some(l) = line {
        let at = TEXT
            .split_inclusive('\n')
            .take(l - 1)
            .map(str::len)
            .sum::<usize>();
        assert_eq!(
            t.cursor.as_ref().map(|c| c.start),
            Some(at),
            "{how}: line {l}"
        );
    }
}

fn open_host(h: &mut H, host: &Path, view: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path: host.to_path_buf(),
        new_tab: false,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(view));
    settle(h);
    settle(h);
}

#[test]
fn every_link_the_app_makes_opens_from_the_command_line_the_preview_and_the_editor() {
    let fx = Fx::new();
    let (target, links) = produced(&fx);
    for (url, line) in &links {
        assert!(!url.contains(['(', ')', ' ']), "{url}");
        let mut h = harness(fx.opts(vec![fx.notes(), PathBuf::from(url)]));
        settle(&mut h);
        landed(&mut h, &target, *line, &format!("command line {url}"));
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let handoff = st(&mut h).dirs.handoff();
    for (url, line) in &links {
        st(&mut h).commands.push(Command::CloseActiveTab);
        settle(&mut h);
        let t0 = std::time::Instant::now();
        while !iron_sheets_core::handoff::hand_over(&handoff, &[url.as_str()]) {
            assert!(t0.elapsed().as_secs() < 5, "the link server never listened");
            h.step();
        }
        settle(&mut h);
        landed(&mut h, &target, *line, &format!("handed over {url}"));
    }
    for (i, (url, line)) in links.iter().enumerate() {
        let host = fx.notes().join(format!("Links {i}.md"));
        std::fs::write(&host, format!("<{url}>\n")).expect("write");
        open_host(&mut h, &host, ViewMode::Preview);
        let r = st(&mut h)
            .ui
            .md_preview
            .hits
            .iter()
            .find(|(_, l)| l.contains(url.as_str()))
            .map_or_else(|| panic!("no preview hit for {url}"), |(r, _)| *r);
        click_pos(&mut h, r.center(), Modifiers::NONE);
        landed(&mut h, &target, *line, &format!("preview click {url}"));

        open_host(&mut h, &host, ViewMode::Source);
        let ed = h.get_by_label("Note editor").rect();
        click_pos(&mut h, ed.min + egui::vec2(60.0, 10.0), Modifiers::COMMAND);
        landed(&mut h, &target, *line, &format!("editor Ctrl+click {url}"));
    }
}
