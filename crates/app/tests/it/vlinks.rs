use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_app_core::modules::{Module, VLINKS};
use iron_sheets_app_core::vlinks::VLinks;
use iron_sheets_core::config::{ViewMode, VlinkWords};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const HOST: &str =
    "# Mentions\n\nI write rust and read the typst guide.\n\n`rust` in code is not a link.\n";

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
}

fn setup() -> (Fx, H, PathBuf) {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Rust.md"), "# Rust\n").expect("write");
    std::fs::write(
        fx.notes().join("Typst Guide.md"),
        "---\naliases: [typst]\n---\n# Typst Guide\n",
    )
    .expect("write");
    let host = fx.notes().join("Mentions.md");
    std::fs::write(&host, HOST).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: host.clone(),
        new_tab: true,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    settle(&mut h);
    (fx, h, host)
}

fn vl(h: &mut H) -> Option<&VLinks> {
    st(h).modules.get::<VLinks>(VLINKS)
}

fn enable_in_settings(h: &mut H) {
    {
        let s = st(h);
        s.settings.open = true;
        s.settings.section = iron_sheets::settings::Section::Extensions;
        s.settings.search = "Virtual".into();
    }
    settle(h);
    h.get_by_role_and_label(Role::CheckBox, "Virtual links")
        .click();
    settle(h);
    st(h).settings.open = false;
    settle(h);
    until(h, "the dictionary", |h| {
        vl(h).is_some_and(|m| m.dict().is_some() && m.in_flight() == 0)
    });
    settle(h);
}

fn decorated(h: &mut H, path: &Path, line: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    if let Some(m) = vl(h) {
        m.decorate(path, line, &[], &mut out);
    }
    out.into_iter().map(|d| d.range).collect()
}

fn caret_center(h: &mut H, byte: usize) -> egui::Pos2 {
    let id = st(h).tabs.active_tab().expect("tab").id;
    st(h)
        .ui
        .editor
        .caret_rect(id, byte)
        .expect("laid out")
        .center()
        + egui::vec2(3.0, 0.0)
}

fn click(h: &mut H, pos: egui::Pos2, modifiers: Modifiers) {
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

fn active(h: &mut H) -> Option<PathBuf> {
    st(h).tabs.active_path().map(|p| p.to_path_buf())
}

fn reopen_host(h: &mut H, host: &Path, mode: ViewMode) {
    st(h).commands.push(Command::OpenPath {
        path: host.to_path_buf(),
        new_tab: false,
        line: None,
    });
    st(h).commands.push(Command::SetViewMode(mode));
    h.event(Event::PointerMoved(egui::pos2(700.0, 650.0)));
    h.key_press(egui::Key::Escape);
    settle(h);
}

fn blue(h: &mut H, name: &str) -> usize {
    let p = shot(h, name);
    let img = image::open(p).expect("png").to_rgba8();
    img.enumerate_pixels()
        .filter(|(x, y, _)| *x > 280 && (100..130).contains(y))
        .filter(|(_, _, p)| p.0[2] as i32 > p.0[0] as i32 + 60)
        .count()
}

#[test]
fn a_name_split_by_bold_is_a_virtual_link_in_the_editor() {
    let (fx, mut h, _host) = setup();
    let line = "Read the **Typst** Guide here.";
    let split = fx.notes().join("Split.md");
    std::fs::write(&split, format!("# Split\n\n{line}\n")).expect("write");
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: split.clone(),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let off = blue(&mut h, "vlinks_split_off");
    enable_in_settings(&mut h);
    assert_eq!(
        decorated(&mut h, &split, line)
            .into_iter()
            .map(|r| &line[r])
            .collect::<Vec<_>>(),
        ["Typst** Guide"]
    );
    let on = blue(&mut h, "vlinks_split_editor");
    assert!(
        on > off + 20,
        "the name across the bold markers is underlined: {on} vs {off}"
    );

    let pos = caret_center(&mut h, "# Split\n\nRead the **T".len());
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    h.get_by_label("Convert to real link").click();
    settle(&mut h);
    assert_eq!(
        st(&mut h).docs.get(&split).map(|d| d.text.clone()),
        Some("# Split\n\nRead the [[Typst Guide]] here.\n".to_string()),
        "the context menu converts without the markers"
    );
}

#[test]
fn virtual_links_show_open_convert_and_follow_the_options() {
    let (fx, mut h, host) = setup();
    assert!(vl(&mut h).is_none(), "off by default: not built");
    let off = blue(&mut h, "vlinks_off");

    enable_in_settings(&mut h);
    let line = "I write rust and read the typst guide.";
    assert_eq!(decorated(&mut h, &host, line), [8..12, 26..37]);
    let d = decorated(&mut h, &host, "rusty typst guide");
    assert_eq!((d.len(), d.first()), (1, Some(&(6..17))));
    let on = blue(&mut h, "vlinks_editor");
    assert!(
        on > off + 20,
        "link-coloured underlines in the editor: {on} vs {off}"
    );

    let at = HOST.find("rust").expect("mention");
    let pos = caret_center(&mut h, at);
    click(&mut h, pos, Modifiers::COMMAND);
    assert_eq!(
        active(&mut h),
        Some(fx.notes().join("Rust.md")),
        "Ctrl+click opens"
    );

    reopen_host(&mut h, &host, ViewMode::Preview);
    settle(&mut h);
    shot(&mut h, "vlinks_preview");
    let r = st(&mut h)
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l == "link:Typst Guide")
        .map(|(r, _)| *r)
        .expect("the alias is a link in the preview");
    assert!(
        !st(&mut h)
            .ui
            .md_preview
            .hits
            .iter()
            .any(|(_, l)| l == "link:Mentions"),
        "no self link"
    );
    click(&mut h, r.center(), Modifiers::NONE);
    assert_eq!(
        active(&mut h),
        Some(fx.notes().join("Typst Guide.md")),
        "a click in the preview opens"
    );

    reopen_host(&mut h, &host, ViewMode::Source);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at + 2..at + 2);
    }
    settle(&mut h);
    st(&mut h).commands.push(Command::ConvertVirtualLink);
    settle(&mut h);
    let now = st(&mut h)
        .docs
        .get(&host)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert_eq!(now, HOST.replacen("rust", "[[Rust|rust]]", 1));
    assert!(
        st(&mut h)
            .docs
            .get_mut(&host)
            .and_then(|d| d.undo())
            .is_some()
    );
    assert_eq!(
        st(&mut h)
            .docs
            .get(&host)
            .map(|d| d.text.clone())
            .unwrap_or_default(),
        HOST,
        "one undo step"
    );

    st(&mut h).config.vlinks_exclude = vec!["Typst Guide".into()];
    st(&mut h).config.vlinks_words = VlinkWords::Any;
    iron_sheets_app_core::settings_model::apply(st(&mut h), false);
    settle(&mut h);
    until(&mut h, "the rebuilt dictionary", |h| {
        vl(h).is_some_and(|m| m.in_flight() == 0)
            && decorated(h, &host, "rusty typst guide") == [0..4, 6..11]
    });
    settle(&mut h);
    let fewer = blue(&mut h, "vlinks_options");
    assert!(
        off < fewer && fewer < on,
        "only typst of the typst guide is a link now: {off} < {fewer} < {on}"
    );

    st(&mut h).config.module_vlinks = false;
    iron_sheets_app_core::settings_model::apply(st(&mut h), false);
    settle(&mut h);
    assert!(vl(&mut h).is_none());
    shot(&mut h, "vlinks_disabled");
}
