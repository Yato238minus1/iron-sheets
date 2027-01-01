mod common;
use common::*;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_app_core::settings_model::apply;
use iron_sheets_core::FileKind;
use std::path::{Path, PathBuf};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn open(h: &mut H, p: &Path) {
    st(h).commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
    settle(h);
}

fn set(h: &mut H, on: bool) {
    let s = st(h);
    let c = &mut s.config;
    for f in [
        &mut c.module_live,
        &mut c.module_kanban,
        &mut c.module_codehl,
        &mut c.module_ligatures,
        &mut c.module_git,
        &mut c.module_calendar,
        &mut c.module_spell,
        &mut c.module_plugins,
        &mut c.module_vlinks,
        &mut c.module_collab,
        &mut c.module_graph,
        &mut c.module_terminal,
        &mut c.module_webview,
        &mut c.module_excalidraw,
        &mut c.module_pdf,
        &mut c.module_office,
        &mut c.module_svg,
        &mut c.render_mermaid,
        &mut c.render_d2,
    ] {
        *f = on;
    }
    s.touch_config();
    apply(s, false);
    settle(h);
}

fn kind(h: &mut H, p: &Path) -> Option<FileKind> {
    st(h).docs.get(p).map(|d| d.kind)
}

fn shots(h: &mut H, name: &str) {
    shot(h, &format!("switches_{name}"));
    for menu in ["Edit", "View"] {
        h.get_by_label(menu).click();
        settle(h);
        shot(h, &format!("switches_{name}_{}", menu.to_ascii_lowercase()));
        h.key_press(egui::Key::Escape);
        settle(h);
    }
    st(h).settings.open = true;
    st(h).settings.section = iron_sheets::settings::Section::Extensions;
    settle(h);
    shot(h, &format!("switches_{name}_settings"));
    st(h).settings.open = false;
    settle(h);
}

#[test]
fn files_of_a_switched_off_viewer_behave_like_in_a_build_without_it() {
    let fx = Fx::new();
    let svg = fx.notes().join("logo.svg");
    let drawing = fx.notes().join("plan.excalidraw.md");
    let table = fx.notes().join("table.csv.xlsx");
    let pdf = fx.notes().join("paper.pdf");
    let xml = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>\n";
    for (p, t) in [
        (&svg, xml),
        (&drawing, "# Text Elements\n\nhello\n"),
        (&table, "not a table"),
        (&pdf, "%PDF-1.4\n"),
    ] {
        std::fs::write(p, t).expect("write");
    }
    let kinds = |h: &mut H| {
        [&svg, &drawing, &table, &pdf].map(|p| {
            let k = FileKind::from_path(p);
            if let Some(open) = kind(h, p) {
                assert_eq!(open, k, "{}", p.display());
            }
            k
        })
    };
    let mut o = fx.opts(vec![fx.notes()]);
    (o.config.module_spell, o.config.module_vlinks) = (true, true);
    o.config.autosave = false;
    let mut h = harness(o);
    h.set_size(vec2(1200.0, 760.0));
    wait_background_idle(&mut h);
    let paths: [&PathBuf; 4] = [&svg, &drawing, &table, &pdf];
    for p in paths {
        open(&mut h, p);
    }
    let on = kinds(&mut h);
    let tabs = st(&mut h).tabs.tabs.len();
    shots(&mut h, "on");
    set(&mut h, false);
    wait_background_idle(&mut h);
    let off = kinds(&mut h);
    let want = [
        FileKind::Image,
        FileKind::Markdown,
        FileKind::Other,
        FileKind::Other,
    ];
    assert_eq!(off, want);
    assert_eq!(st(&mut h).tabs.tabs.len(), tabs, "the tabs stay");
    let index = st(&mut h).indexer.index();
    let listed = index
        .read()
        .notes()
        .find(|n| n.path == drawing)
        .map(|n| n.kind);
    assert_eq!(listed, Some(FileKind::Markdown), "indexed again");
    open(&mut h, &fx.notes().join("Welcome.md"));
    shots(&mut h, "off");
    for gone in ["Collaboration", "Live", "Graph", "Git", "Calendar"] {
        assert!(h.query_all_by_label(gone).next().is_none(), "{gone}");
    }
    set(&mut h, true);
    wait_background_idle(&mut h);
    assert_eq!(kinds(&mut h), on, "back without a restart");

    if cfg!(feature = "svg") {
        open(&mut h, &svg);
        let doc = st(&mut h).docs.get_mut(&svg).expect("open as text");
        assert!(doc.apply_edit(0..0, "<!-- mine -->"));
        set(&mut h, false);
        let doc = st(&mut h).docs.get(&svg).expect("unsaved text is kept");
        assert!(doc.is_dirty() && doc.text.starts_with("<!-- mine -->"));
        assert_eq!(doc.kind, FileKind::Svg, "still shown as text until saved");
    }
}
