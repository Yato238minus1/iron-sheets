use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

pub(crate) fn cut_off(h: &H, area: egui::Rect) -> Vec<String> {
    use egui::Role::*;
    let mut out = Vec::new();
    let root = h.root();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        stack.extend(n.children());
        let a = n.accesskit_node();
        let interactive = matches!(
            a.role(),
            Button | CheckBox | TextInput | RadioButton | ComboBox | Slider | SpinButton | Link
        );
        let tab_close = a.label().is_some_and(|l| l.starts_with("Close "));
        if !interactive || tab_close || a.bounding_box().is_none() {
            continue;
        }
        let r = n.rect();
        if interactive
            && r.is_positive()
            && area.contains(r.left_center())
            && r.right() > area.right() + 0.5
        {
            out.push(format!("{:?} {:?} {:?}", a.role(), a.label(), r));
        }
    }
    out
}

#[test]
fn every_sidebar_view_fits_a_narrow_sidebar() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.sidebar_width = 220.0;
    let mut h = harness(o);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let mut bad = Vec::new();
    for w in [180.0, 220.0, 260.0, 300.0] {
        st(&mut h).config.sidebar_width = w;
        for &v in SidebarView::ALL {
            st(&mut h).commands.push(Command::SetSidebarView(v));
            settle(&mut h);
            let hide = h.get_by_label("Hide sidebar").rect();
            let area = egui::Rect::from_min_max(
                egui::pos2(0.0, hide.bottom() + 8.0),
                egui::pos2(hide.left() - 4.0, 690.0),
            );
            for c in cut_off(&h, area) {
                bad.push(format!("{w} {}: {c}", v.id()));
            }
            if w == 220.0 {
                shot(&mut h, &format!("narrow_{}", v.id()));
            }
        }
    }
    assert!(bad.is_empty(), "cut off at the right:\n{}", bad.join("\n"));
}

#[test]
fn the_symbol_panel_fits_every_narrow_width_also_as_a_sidebar_tab() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Symbols));
    settle(&mut h);
    let mut bad = Vec::new();
    for tabs in [false, true] {
        if tabs {
            st(&mut h).ui.dock.dock_view(
                SidebarView::Outline,
                iron_sheets_app_core::layout::Area::Left,
            );
            st(&mut h)
                .commands
                .push(Command::SetSidebarView(SidebarView::Symbols));
        }
        for w in (160..=340).step_by(9) {
            st(&mut h).config.sidebar_width = w as f32;
            settle(&mut h);
            let hide = h.get_by_label("Hide sidebar").rect();
            let area = egui::Rect::from_min_max(
                egui::pos2(0.0, hide.bottom() + 8.0),
                egui::pos2(hide.left() - 4.0, 690.0),
            );
            for c in cut_off(&h, area) {
                bad.push(format!("{w} tabs={tabs}: {c}"));
            }
        }
        shot(&mut h, &format!("narrow_symbols_tabs_{tabs}"));
    }
    assert!(bad.is_empty(), "cut off at the right:\n{}", bad.join("\n"));
}

#[cfg(feature = "git")]
#[test]
fn the_git_panel_fits_a_narrow_sidebar() {
    use iron_sheets_app_core::git::{GitAvailability, GitModule};
    let git = |dir: &std::path::Path, args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let fx = Fx::new();
    if !git(&fx.notes(), &["init", "-b", "main"]) {
        return;
    }
    git(&fx.notes(), &["config", "user.email", "test@example.com"]);
    git(&fx.notes(), &["config", "user.name", "Test"]);
    git(&fx.notes(), &["add", "."]);
    git(&fx.notes(), &["commit", "-m", "init"]);
    std::fs::write(fx.notes().join("Ideas.md"), "changed\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let t0 = std::time::Instant::now();
    while !GitModule::of(st(&mut h))
        .is_some_and(|g| g.snapshot().availability == GitAvailability::Ready)
    {
        assert!(t0.elapsed().as_secs() < 10, "git ready");
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Git));
    let mut bad = Vec::new();
    for w in [180.0, 220.0, 260.0] {
        st(&mut h).config.sidebar_width = w;
        settle(&mut h);
        let hide = h.get_by_label("Hide sidebar").rect();
        let area = egui::Rect::from_min_max(
            egui::pos2(0.0, hide.bottom()),
            egui::pos2(hide.right() + 4.0, 690.0),
        );
        bad.extend(cut_off(&h, area).into_iter().map(|c| format!("{w}: {c}")));
    }
    st(&mut h).config.sidebar_width = 220.0;
    settle(&mut h);
    shot(&mut h, "narrow_git");
    assert!(bad.is_empty(), "cut off at the right:\n{}", bad.join("\n"));
}

#[test]
fn every_settings_section_fits_the_narrowest_settings_window() {
    use iron_sheets::settings::Section;
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.set_size(egui::vec2(540.0, 720.0));
    wait_background_idle(&mut h);
    let mut bad = Vec::new();
    let mut window_right = None;
    for s in Section::ALL {
        let st = st(&mut h);
        st.settings.open = true;
        st.settings.section = s;
        settle(&mut h);
        let area = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(536.0, 720.0));
        bad.extend(cut_off(&h, area).into_iter().map(|c| format!("{s:?}: {c}")));
        let reset = h.get_by_label("Reset all").rect().right();
        if (reset - *window_right.get_or_insert(reset)).abs() > 0.5 {
            bad.push(format!(
                "{s:?}: a row widened the window: Reset all ends at {reset}"
            ));
        }
        shot(&mut h, &format!("narrow_settings_{s:?}"));
    }
    assert!(bad.is_empty(), "cut off at the right:\n{}", bad.join("\n"));
}

#[test]
fn dialogs_and_popups_fit_a_narrow_window() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.set_size(egui::vec2(420.0, 640.0));
    wait_background_idle(&mut h);
    let area = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(420.0, 640.0));
    let mut bad = Vec::new();
    let opens: Vec<(&str, Command)> = vec![
        ("palette", Command::CommandPalette),
        ("quick_open", Command::QuickOpen),
        ("new_note", Command::NewNote { dir: None }),
        ("new_workspace", Command::NewWorkspace),
        ("export", Command::Export),
        ("about", Command::About),
        ("regex_help", Command::RegexHelp),
        ("recent_messages", Command::RecentMessages),
        (
            "trash",
            Command::Trash {
                path: fx.notes().join("Ideas.md"),
            },
        ),
    ];
    for (name, c) in opens {
        st(&mut h).commands.push(c);
        settle(&mut h);
        bad.extend(
            cut_off(&h, area)
                .into_iter()
                .map(|c| format!("{name}: {c}")),
        );
        shot(&mut h, &format!("narrow_dialog_{name}"));
        h.key_press(egui::Key::Escape);
        settle(&mut h);
    }
    assert!(bad.is_empty(), "cut off at the right:\n{}", bad.join("\n"));
}

#[cfg(feature = "collab")]
#[test]
fn the_live_collaboration_panel_fits_a_narrow_sidebar() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Collab));
    let mut bad = Vec::new();
    for w in [180.0, 220.0, 260.0, 300.0] {
        st(&mut h).config.sidebar_width = w;
        settle(&mut h);
        let hide = h.get_by_label("Hide sidebar").rect();
        let area = egui::Rect::from_min_max(
            egui::pos2(0.0, hide.bottom()),
            egui::pos2(hide.right() + 4.0, 690.0),
        );
        bad.extend(cut_off(&h, area).into_iter().map(|c| format!("{w}: {c}")));
        shot(&mut h, &format!("narrow_collab_{w}"));
    }
    assert!(bad.is_empty(), "cut off at the right:\n{}", bad.join("\n"));
}
