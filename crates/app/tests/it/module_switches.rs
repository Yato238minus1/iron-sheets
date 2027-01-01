use crate::common::*;
use egui::accesskit::Role;
use egui::{Key, vec2};
use egui_kittest::kittest::Queryable;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::palette_model::{PaletteMode, PaletteModel, RowKind};
use iron_sheets_app_core::settings_model::{apply, keyboard_rows};
use iron_sheets_core::config::AppConfig;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

struct Case {
    switch: fn(&mut AppConfig) -> &mut bool,
    row: &'static str,
    option: Option<&'static str>,
    menu: Option<(&'static [&'static str], &'static str)>,
    command: Option<&'static str>,
    view: Option<(SidebarView, &'static str)>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            switch: |c| &mut c.module_live,
            row: "Live preview",
            option: Some("Live button"),
            menu: Some((&["View", "Editor mode"], "Live preview")),
            command: Some("view.live"),
            view: None,
        },
        Case {
            switch: |c| &mut c.module_ligatures,
            row: "Ligatures",
            option: Some("Ligatures in code"),
            menu: None,
            command: None,
            view: None,
        },
        Case {
            switch: |c| &mut c.module_vlinks,
            row: "Virtual links",
            option: Some("Virtual link colour"),
            menu: None,
            command: Some("vlinks.convert"),
            view: None,
        },
        #[cfg(feature = "git")]
        Case {
            switch: |c| &mut c.module_git,
            row: "Git integration",
            option: Some("Git author name"),
            menu: Some((&["Edit"], "Git: next change")),
            command: Some("git.fetch"),
            view: Some((SidebarView::Git, "Git")),
        },
        #[cfg(feature = "calendar")]
        Case {
            switch: |c| &mut c.module_calendar,
            row: "Calendar",
            option: Some("Daily note name"),
            menu: Some((&["File"], "Open today's daily note")),
            command: Some("note.insert_template"),
            view: Some((SidebarView::Calendar, "Calendar")),
        },
        #[cfg(feature = "spell")]
        Case {
            switch: |c| &mut c.module_spell,
            row: "Spell check",
            option: Some("Personal word list"),
            menu: Some((&["Edit"], "Fix spelling at the caret")),
            command: Some("edit.spell_fix"),
            view: None,
        },
        #[cfg(feature = "plugins")]
        Case {
            switch: |c| &mut c.module_plugins,
            row: "Plugins",
            option: Some("Confirm before replacing a plugin"),
            menu: Some((&["View", "Sidebar"], "Plugins")),
            command: Some("plugins.reload"),
            view: Some((SidebarView::Plugins, "Plugins")),
        },
        #[cfg(feature = "collab")]
        Case {
            switch: |c| &mut c.module_collab,
            row: "Live collaboration",
            option: Some("Your caret colour"),
            menu: Some((&[], "Collaboration")),
            command: Some("collab.join"),
            view: Some((SidebarView::Collab, "Live collaboration")),
        },
        #[cfg(feature = "graph")]
        Case {
            switch: |c| &mut c.module_graph,
            row: "Graph view",
            option: Some("Graph: show orphans"),
            menu: Some((&["View"], "Graph view")),
            command: Some("view.graph"),
            view: Some((SidebarView::Graph, "Graph")),
        },
        #[cfg(feature = "terminal")]
        Case {
            switch: |c| &mut c.module_terminal,
            row: "Terminal",
            option: Some("Terminal shell"),
            menu: Some((&["View"], "New terminal")),
            command: Some("term.new"),
            view: None,
        },
        #[cfg(feature = "webview")]
        Case {
            switch: |c| &mut c.module_webview,
            row: "Browser tabs",
            option: Some("Search engine"),
            menu: Some((&["File"], "New browser tab")),
            command: Some("web.new"),
            view: None,
        },
        #[cfg(feature = "d2")]
        Case {
            switch: |c| &mut c.render_d2,
            row: "Render D2 diagrams",
            option: Some("D2 layout engine"),
            menu: Some((&["File", "Export"], "D2 diagram...")),
            command: Some("d2.format"),
            view: None,
        },
    ]
}

fn set(h: &mut H, on: bool, cases: &[&Case]) {
    let s = st(h);
    for c in cases {
        *(c.switch)(&mut s.config) = on;
    }
    s.touch_config();
    apply(s, false);
    settle(h);
}

fn check(h: &mut H, c: &Case, on: bool) {
    let row = c.row;
    if let Some((path, label)) = c.menu {
        for m in path {
            h.get_by_role_and_label(Role::Button, m).click();
            settle(h);
        }
        let found = h.query_all_by_label_contains(label).next().is_some();
        assert_eq!(found, on, "{row}: menu entry {label}");
        for _ in path {
            h.key_press(Key::Escape);
            settle(h);
        }
    }
    if let Some(id) = c.command {
        let all = &st(h).keymap;
        let title = all.entries[all.index_of(id).expect("command")].title;
        let mut m = PaletteModel::default();
        m.begin(PaletteMode::Commands);
        m.query = title.into();
        m.refresh(st(h));
        let listed =
            (m.rows().iter()).any(|r| matches!(r.kind, RowKind::Cmd(_)) && r.name == title);
        assert_eq!(listed, on, "{row}: {title} in the palette");
        let keys = &st(h).keymap;
        let i = keys.index_of(id).expect("command");
        let listed = keyboard_rows(keys, "").contains(&i);
        assert_eq!(listed, on, "{row}: {title} in the shortcut settings");
    }
    if let Some((_, label)) = c.view {
        let tab = h.query_all_by_label(label).any(|n| n.rect().left() < 700.0);
        assert_eq!(tab, on, "{row}: sidebar icon {label}");
    }
    for (label, want) in [(Some(c.row), true), (c.option, on)] {
        let Some(label) = label else { continue };
        st(h).settings.open = true;
        st(h).settings.search = label.into();
        settle(h);
        let found = h.query_all_by_label_contains(label);
        let shown = found.filter(|n| n.rect().left() > 200.0).count() > 0;
        assert_eq!(shown, want, "{row}: settings row {label}");
        st(h).settings.open = false;
        st(h).settings.search.clear();
        settle(h);
    }
}

fn open(fx: &Fx) -> H {
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.sidebar_width = 640.0;
    (o.config.module_spell, o.config.module_vlinks) = (true, true);
    let mut h = harness(o);
    h.set_size(vec2(1500.0, 900.0));
    wait_background_idle(&mut h);
    h
}

#[test]
fn a_switched_off_module_leaves_no_trace_and_comes_back() {
    let fx = Fx::new();
    let mut h = open(&fx);
    for c in &cases() {
        check(&mut h, c, true);
        set(&mut h, false, &[c]);
        check(&mut h, c, false);
        set(&mut h, true, &[c]);
        check(&mut h, c, true);
    }
}

#[cfg(all(feature = "graph", feature = "collab"))]
#[test]
fn an_open_view_of_a_switched_off_module_closes_and_a_docked_one_comes_back() {
    use iron_sheets::command::Command;
    let fx = Fx::new();
    let mut h = open(&fx);
    st(&mut h).commands.push(Command::OpenGraph);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Collab));
    settle(&mut h);
    assert!(st(&mut h).ui.dock.in_main(SidebarView::Graph));
    let all = cases();
    let gone: Vec<&Case> = all
        .iter()
        .filter(|c| matches!(c.row, "Graph view" | "Live collaboration"))
        .collect();
    set(&mut h, false, &gone);
    assert_eq!(st(&mut h).sidebar_view, SidebarView::Files);
    for v in [SidebarView::Graph, SidebarView::Collab] {
        assert!(!st(&mut h).ui.dock.layout.contains(v.tab_id()), "{v:?}");
    }
    st(&mut h).commands.push(Command::OpenGraph);
    settle(&mut h);
    assert!(!st(&mut h).ui.dock.in_main(SidebarView::Graph));
    set(&mut h, true, &gone);
    assert!(st(&mut h).ui.dock.in_main(SidebarView::Graph));
    assert_eq!(st(&mut h).sidebar_view, SidebarView::Files);
}
