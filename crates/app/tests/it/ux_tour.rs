use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::{Command, all_commands};
use iron_sheets::menu::{E, MENUS};
use iron_sheets::settings::{self, Section, SettingsUi};
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_core::config::ViewMode;
use std::fmt::Write as _;
use std::path::PathBuf;

type H = egui_kittest::Harness<'static, Slot>;

fn off() -> bool {
    std::env::var_os("IRON_SHEETS_UX_TOUR").is_none()
}

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn out_dir() -> PathBuf {
    let base = std::env::var_os("IRON_SHEETS_SHOTS_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots"),
        PathBuf::from,
    );
    let dir = base.join("ux");
    std::fs::create_dir_all(&dir).expect("ux shots dir");
    dir
}

fn snap(h: &mut H, name: &str) {
    out_dir();
    shot(h, &format!("ux/{name}"));
}

fn run(h: &mut H, cmd: Command) {
    st(h).commands.push(cmd);
    settle(h);
}

fn open(h: &mut H, path: PathBuf) {
    run(
        h,
        Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        },
    );
}

fn type_text(h: &mut H, s: &str) {
    h.event(Event::Text(s.into()));
    settle(h);
}

fn esc(h: &mut H) {
    h.key_press(Key::Escape);
    settle(h);
}

fn right_click_at(h: &mut H, pos: egui::Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn right_click(h: &mut H, label: &str) {
    let pos = h.get_by_label(label).rect().center();
    right_click_at(h, pos);
}

fn tab_pos(h: &H, title: &str) -> egui::Pos2 {
    h.query_all_by_role(egui::accesskit::Role::Tab)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l == title))
        .map_or_else(
            || {
                let all: Vec<_> = h
                    .query_all_by_role(egui::accesskit::Role::Tab)
                    .map(|n| n.accesskit_node().label())
                    .collect();
                panic!("tab {title} in {all:?}")
            },
            |n| n.rect().center(),
        )
}

fn work_done(h: &mut H) {
    for _ in wait_frames() {
        h.step();
        if background_work(h).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(h);
}

fn app(size: egui::Vec2) -> (Fx, H) {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    h.set_size(size);
    wait_background_idle(&mut h);
    (fx, h)
}

fn submenus(list: &[E]) -> Vec<String> {
    list.iter()
        .filter_map(|e| match e {
            E::Sub(l, _) => Some(tr(l).to_string()),
            E::Workspaces => Some(tr("Switch workspace").to_string()),
            E::RemoveFolder => Some(tr("Remove folder").to_string()),
            _ => None,
        })
        .collect()
}

fn dump_menu(out: &mut String, list: &[E], depth: usize) {
    let pad = "  ".repeat(depth + 1);
    for e in list {
        match e {
            E::C(id) | E::L(id, _) => {
                let label = match e {
                    E::L(_, l) => tr(l).to_string(),
                    _ => all_commands()
                        .iter()
                        .find(|c| c.id == *id)
                        .map_or_else(|| format!("({id})"), |c| tr(c.title).to_string()),
                };
                let _ = writeln!(out, "{pad}{label}");
            }
            E::Sep => {
                let _ = writeln!(out, "{pad}--");
            }
            E::Sub(l, sub) => {
                let _ = writeln!(out, "{pad}{} >", tr(l));
                dump_menu(out, sub, depth + 1);
            }
            E::Workspaces => {
                let _ = writeln!(out, "{pad}Switch workspace >");
            }
            E::RemoveFolder => {
                let _ = writeln!(out, "{pad}Remove folder >");
            }
            E::PreviewFont => {
                let _ = writeln!(out, "{pad}Preview font >");
            }
        }
    }
}

fn open_menu(h: &mut H, menu: &'static str) {
    h.get_by_label(tr(menu)).click();
    settle(h);
}

#[test]
fn tour_menus() {
    if off() {
        return;
    }
    let (fx, mut h) = app(vec2(1100.0, 900.0));
    open(&mut h, fx.notes().join("Welcome.md"));
    let mut dump = String::new();
    for (menu, list) in MENUS {
        let _ = writeln!(dump, "## {menu}");
        dump_menu(&mut dump, list, 0);
        open_menu(&mut h, menu);
        snap(&mut h, &format!("menu_{}", menu.to_lowercase()));
        for sub in submenus(list) {
            let pos = h
                .query_all_by_label(&sub)
                .last()
                .map_or_else(|| panic!("{menu}/{sub}"), |n| n.rect().center());
            h.hover_at(pos);
            for _ in 0..4 {
                h.step();
            }
            settle(&mut h);
            snap(
                &mut h,
                &format!(
                    "menu_{}_{}",
                    menu.to_lowercase(),
                    sub.to_lowercase().replace([' ', '/'], "_")
                ),
            );
        }
        esc(&mut h);
    }
    std::fs::write(out_dir().join("menus.txt"), dump).expect("menus.txt");
}

#[test]
fn tour_overlays() {
    if off() {
        return;
    }
    let (fx, mut h) = app(vec2(1100.0, 720.0));
    snap(&mut h, "main_no_tabs");
    open(&mut h, fx.notes().join("Welcome.md"));
    snap(&mut h, "main_note_default_view");
    run(&mut h, Command::CommandPalette);
    snap(&mut h, "palette_open");
    type_text(&mut h, "new");
    snap(&mut h, "palette_typed_new");
    type_text(&mut h, "zzqx");
    snap(&mut h, "palette_no_match");
    esc(&mut h);
    run(&mut h, Command::QuickOpen);
    snap(&mut h, "quick_open");
    type_text(&mut h, "pla");
    snap(&mut h, "quick_open_typed");
    type_text(&mut h, "zzqx");
    snap(&mut h, "quick_open_no_match");
    esc(&mut h);
    run(
        &mut h,
        Command::GlobalSearch {
            query: Some("Plan".into()),
        },
    );
    wait_background_idle(&mut h);
    snap(&mut h, "search_results");
    run(
        &mut h,
        Command::GlobalSearch {
            query: Some("zzqxnothing".into()),
        },
    );
    wait_background_idle(&mut h);
    snap(&mut h, "search_no_results");
    run(&mut h, Command::GlobalSearch { query: None });
    snap(&mut h, "search_empty_query");
    run(&mut h, Command::SetViewMode(ViewMode::Source));
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    settle(&mut h);
    snap(&mut h, "find_bar");
    type_text(&mut h, "zzqx");
    snap(&mut h, "find_no_match");
    esc(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::H);
    settle(&mut h);
    snap(&mut h, "find_replace");
    esc(&mut h);
}

#[test]
fn tour_settings() {
    if off() {
        return;
    }
    let (_fx, mut h) = app(vec2(1100.0, 900.0));
    let mut dump = String::new();
    for s in Section::ALL {
        let st_ = st(&mut h);
        st_.settings.open = true;
        st_.settings.section = s;
        let n = if s == Section::Keyboard {
            settings::keyboard_rows(&st_.keymap, "").len()
        } else {
            settings::visible_items(&SettingsUi::default(), s).len()
        };
        let _ = writeln!(dump, "{s:?}: {n} rows");
        settle(&mut h);
        snap(&mut h, &format!("settings_{s:?}").to_lowercase());
    }
    std::fs::write(out_dir().join("settings.txt"), dump).expect("settings.txt");
    h.get_by_label("Search settings").type_text("font");
    settle(&mut h);
    snap(&mut h, "settings_search_font");
}

#[test]
fn tour_tree_tabs_and_dialogs() {
    if off() {
        return;
    }
    let (fx, mut h) = app(vec2(1100.0, 720.0));
    open(&mut h, fx.notes().join("Welcome.md"));
    open(&mut h, fx.notes().join("Ideas.md"));
    right_click(&mut h, "Reading.md");
    snap(&mut h, "tree_ctx_file");
    esc(&mut h);
    right_click(&mut h, "Projects");
    snap(&mut h, "tree_ctx_folder");
    esc(&mut h);
    right_click(&mut h, "notes");
    snap(&mut h, "tree_ctx_root");
    esc(&mut h);
    let at = tab_pos(&h, "Welcome.md");
    right_click_at(&mut h, at);
    snap(&mut h, "tab_ctx");
    esc(&mut h);

    run(&mut h, Command::NewTab);
    snap(&mut h, "empty_tab");

    run(&mut h, Command::NewNote { dir: None });
    snap(&mut h, "dlg_new_note");
    type_text(&mut h, "bad:name?");
    snap(&mut h, "dlg_new_note_invalid");
    esc(&mut h);
    run(
        &mut h,
        Command::NewFolder {
            parent: Some(fx.notes()),
        },
    );
    snap(&mut h, "dlg_new_folder");
    type_text(&mut h, "a|b");
    snap(&mut h, "dlg_new_folder_invalid");
    esc(&mut h);
    run(
        &mut h,
        Command::Rename {
            path: fx.notes().join("Reading.md"),
        },
    );
    snap(&mut h, "dlg_rename");
    esc(&mut h);
    run(&mut h, Command::NewWorkspace);
    snap(&mut h, "dlg_new_workspace");
    esc(&mut h);
    run(&mut h, Command::AddRootByPath);
    work_done(&mut h);
    snap(&mut h, "dlg_add_folder_by_path");
    esc(&mut h);

    run(
        &mut h,
        Command::Trash {
            path: fx.notes().join("Reading.md"),
        },
    );
    snap(&mut h, "confirm_trash");
    esc(&mut h);
    run(
        &mut h,
        Command::OpenLink {
            note: "MissingNote".into(),
            heading: None,
            from: Some(fx.notes().join("Welcome.md")),
            new_tab: false,
        },
    );
    snap(&mut h, "confirm_create_missing_link");
    esc(&mut h);
    run(&mut h, Command::DeleteWorkspace);
    snap(&mut h, "confirm_delete_workspace");
    esc(&mut h);

    st(&mut h).config.autosave = false;
    let idea = fx.notes().join("Ideas.md");
    open(&mut h, idea.clone());
    st(&mut h)
        .docs
        .get_mut(&idea)
        .expect("doc")
        .apply_edit(0..0, "dirty ");
    settle(&mut h);
    snap(&mut h, "tab_dirty");
    let idx = st(&mut h).tabs.active.expect("active");
    run(&mut h, Command::CloseTab(idx));
    snap(&mut h, "confirm_unsaved");
    esc(&mut h);

    st(&mut h).status.info("Saved Ideas.md");
    settle(&mut h);
    snap(&mut h, "status_info");
    st(&mut h)
        .status
        .error("Could not read Broken.md: permission denied");
    settle(&mut h);
    snap(&mut h, "status_error");
    st(&mut h).notify(
        "Moved Reading.md to the trash",
        Some(("Undo", Command::Rescan)),
        30,
    );
    settle(&mut h);
    snap(&mut h, "toast_with_action");
}

#[test]
fn tour_sidebars_and_views() {
    if off() {
        return;
    }
    let (fx, mut h) = app(vec2(1100.0, 720.0));
    open(&mut h, fx.notes().join("Reading.md"));
    open(&mut h, fx.notes().join("Welcome.md"));
    for (v, name) in [
        (SidebarView::Files, "files"),
        (SidebarView::Outline, "outline"),
        (SidebarView::Links, "links"),
        (SidebarView::Symbols, "symbols"),
        (SidebarView::Calendar, "calendar"),
        (SidebarView::History, "history"),
        (SidebarView::Tags, "tags"),
    ] {
        run(&mut h, Command::SetSidebarView(v));
        work_done(&mut h);
        snap(&mut h, &format!("sidebar_{name}"));
    }
    run(&mut h, Command::SetSidebarView(SidebarView::Files));
    for (m, name) in [
        (ViewMode::Source, "source"),
        (ViewMode::Live, "live"),
        (ViewMode::Split, "split"),
        (ViewMode::Preview, "preview"),
    ] {
        run(&mut h, Command::SetViewMode(m));
        work_done(&mut h);
        snap(&mut h, &format!("view_md_{name}"));
    }

    open(&mut h, fx.journal().join("picture.png"));
    work_done(&mut h);
    snap(&mut h, "image_view");

    open(&mut h, fx.journal().join("Report.typ"));
    run(&mut h, Command::SetViewMode(ViewMode::Split));
    for _ in 0..60 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    work_done(&mut h);
    snap(&mut h, "typst_split");

    let pdf = fx.notes().join("Guide.pdf");
    std::fs::write(
        &pdf,
        crate::pdf::test_pdf_bytes(
            &[
                ("Chapter 1: Overview", (0.25, 0.55, 0.90)),
                ("Chapter 2: Details", (0.85, 0.35, 0.25)),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("pdf");
    open(&mut h, pdf);
    for _ in wait_frames() {
        h.step();
        let st_ = &h.state_mut().app().state;
        if st_.ui.pdf_preview.in_flight() == 0 && h.query_by_label("/ 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(&mut h);
    snap(&mut h, "pdf_view");

    let broken = fx.notes().join("Broken.pdf");
    std::fs::write(&broken, b"not a pdf").expect("broken");
    open(&mut h, broken);
    work_done(&mut h);
    snap(&mut h, "pdf_failed");

    run(&mut h, Command::About);
    snap(&mut h, "about");
    run(&mut h, Command::OpenGraph);
    work_done(&mut h);
    snap(&mut h, "graph");
}

#[test]
fn tour_first_start() {
    if off() {
        return;
    }
    let fx = Fx::new();
    let mut o = fx.opts(vec![]);
    o.workspace = None;
    let mut h = harness(o);
    work_done(&mut h);
    snap(&mut h, "first_start");
}
