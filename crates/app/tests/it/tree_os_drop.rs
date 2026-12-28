use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Pos2};
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

#[derive(Debug)]
struct OsFile(PathBuf);

impl egui::DroppedFile for OsFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn hover(h: &mut H, at: Pos2, p: &Path) {
    h.event(Event::PointerMoved(at));
    h.input_mut().hovered_files = vec![egui::HoveredFile {
        path: Some(p.to_path_buf()),
        ..Default::default()
    }];
    h.step();
    h.step();
}

fn drop_at(h: &mut H, at: Pos2, p: &Path) {
    hover(h, at, p);
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files = vec![std::sync::Arc::new(OsFile(p.to_path_buf()))];
    h.step();
    settle(h);
}

fn wait_for(h: &mut H, p: &Path) {
    let t0 = std::time::Instant::now();
    while !p.exists() && t0.elapsed() < Duration::from_secs(10) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(h);
}

#[test]
fn os_files_dropped_on_a_tree_folder_are_copied_there() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let outside = fx.dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("mkdir");
    let src = outside.join("Dropped.md");
    std::fs::write(&src, "# Dropped\n").expect("write");
    let journal_row = h
        .get_all_by_label("2024-01-02.md")
        .next()
        .expect("journal row")
        .rect()
        .center();
    hover(&mut h, journal_row, &src);
    shot(&mut h, "tree_os_drop_hover");
    drop_at(&mut h, journal_row, &src);
    let first = fx.journal().join("Dropped.md");
    wait_for(&mut h, &first);
    assert_eq!(
        std::fs::read_to_string(&first).expect("copied"),
        "# Dropped\n"
    );
    assert!(src.exists(), "the original stays");
    drop_at(&mut h, journal_row, &src);
    settle(&mut h);
    h.get_by_label("Keep both").click();
    settle(&mut h);
    let second = fx.journal().join("Dropped (2).md");
    wait_for(&mut h, &second);
    assert!(second.exists());
    shot(&mut h, "tree_os_drop_done");
    h.get_all_by_label("Welcome.md")
        .next()
        .expect("row")
        .click();
    settle(&mut h);
    let editor = h.get_by_role(Role::MultilineTextInput).rect().center();
    drop_at(&mut h, editor, &src);
    assert!(
        matches!(
            h.state_mut().app().state.dialogs.current,
            Some(iron_sheets::dialogs::Dialog::Confirm { .. })
        ),
        "a file from outside dropped into a note asks: copy or link"
    );
    shot(&mut h, "editor_os_drop_external_ask");
    h.get_by_label("Link the original").click();
    settle(&mut h);
    let text = h
        .state_mut()
        .app()
        .state
        .docs
        .get(&fx.notes().join("Welcome.md"))
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert!(text.contains("[Dropped.md](<"), "{text}");
    assert!(!fx.journal().join("Dropped (3).md").exists());
}

#[test]
fn an_os_folder_on_the_empty_tree_space_asks_to_join_the_workspace() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let extra = fx.dir.path().join("Extra");
    std::fs::create_dir_all(&extra).expect("mkdir");
    let tree = h
        .get_all_by_role(Role::TreeItem)
        .map(|n| n.rect())
        .reduce(egui::Rect::union)
        .expect("rows");
    let below = egui::pos2(tree.center().x, tree.bottom() + 60.0);
    hover(&mut h, below, &extra);
    shot(&mut h, "tree_os_drop_folder_hover");
    drop_at(&mut h, below, &extra);
    shot(&mut h, "tree_os_drop_folder_ask");
    h.get_by_role_and_label(Role::Button, "Add").click();
    settle(&mut h);
    assert!(h.state_mut().app().state.workspace.roots.contains(&extra));
    assert!(
        !fx.notes().join("Extra").exists(),
        "not copied into the root"
    );
}

#[test]
fn an_os_file_from_the_workspace_dropped_on_the_editor_is_linked_with_a_ghost_first() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    let welcome = fx.notes().join("Welcome.md");
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: welcome.clone(),
            new_tab: false,
            line: None,
        });
    settle(&mut h);
    let tabs = h.state_mut().app().state.tabs.tabs.len();
    let at = "# Welcome\n\nStart".len();
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab").id;
    let target = st.ui.editor.caret_rect(tab, at).expect("caret").center();
    let pic = fx.journal().join("picture.png");
    hover(&mut h, target, &pic);
    let ghost = h
        .state_mut()
        .app()
        .state
        .ui
        .editor
        .drop_ghost()
        .map(|g| (g.1, g.2.to_string()));
    assert_eq!(ghost, Some((at, "![[picture.png]]".to_string())));
    shot(&mut h, "editor_os_drop_ghost");
    drop_at(&mut h, target, &pic);
    let st = &mut h.state_mut().app().state;
    assert!(
        st.docs.get(&welcome).is_some_and(|d| d
            .text
            .starts_with("# Welcome\n\nStart![[picture.png]] with")),
        "linked at the ghost"
    );
    assert_eq!(st.tabs.tabs.len(), tabs, "not opened as a tab");
    let outside = fx.dir.path().join("outside.md");
    std::fs::write(&outside, "# Outside\n").expect("write");
    hover(&mut h, target, &outside);
    assert_eq!(
        h.state_mut()
            .app()
            .state
            .ui
            .editor
            .drop_ghost()
            .map(|g| g.2.to_string()),
        Some("outside.md".to_string()),
        "an outside file shows its name where it lands"
    );
    drop_at(&mut h, target, &outside);
    h.get_by_label("Copy into workspace").click();
    settle(&mut h);
    let copied = fx.notes().join("assets").join("outside.md");
    wait_for(&mut h, &copied);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(
        st.docs.get(&welcome).is_some_and(|d| d
            .text
            .starts_with("# Welcome\n\nStart[[outside.md]]![[picture.png]]")),
        "copied into assets and linked where it was dropped: {:?}",
        st.docs.get(&welcome).map(|d| d.text.clone())
    );
    assert_eq!(st.tabs.tabs.len(), tabs, "not opened as a tab");
}

#[test]
fn files_dropped_on_a_typst_note_become_typst_calls() {
    let fx = Fx::new();
    let note = fx.journal().join("Report.typ");
    let mut h = harness(fx.opts(vec![fx.journal()]));
    let state = &mut h.state_mut().app().state;
    state
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: note.clone(),
            new_tab: false,
            line: None,
        });
    settle(&mut h);
    let source = iron_sheets_core::config::ViewMode::Source;
    let source = iron_sheets::command::Command::SetViewMode(source);
    h.state_mut().app().state.commands.push(source);
    settle(&mut h);
    wait_background_idle(&mut h);
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab").id;
    let at = "= Report\n\n".len();
    let target = st.ui.editor.caret_rect(tab, at).expect("caret").center();
    let inside = fx.journal().join("part.typ");
    std::fs::write(&inside, "Part\n").expect("write");
    hover(&mut h, target, &inside);
    shot(&mut h, "typst-drop-ghost");
    drop_at(&mut h, target, &inside);
    let text = |h: &mut H| {
        let docs = &h.state_mut().app().state.docs;
        docs.get(&note).map(|d| d.text.clone()).unwrap_or_default()
    };
    let now = text(&mut h);
    assert!(now.contains("\n\n#include \"part.typ\";Some"), "{now}");
    let outside = fx.dir.path().join("far.png");
    std::fs::write(&outside, "x").expect("write");
    drop_at(&mut h, target, &outside);
    h.get_by_label("Copy into workspace").click();
    settle(&mut h);
    wait_for(&mut h, &fx.journal().join("assets").join("far.png"));
    let now = text(&mut h);
    assert!(now.contains("#image(\"assets/far.png\")"), "{now}");
    let more = ["one.typ", "two.typ"].map(|n| fx.journal().join(n));
    for p in &more {
        std::fs::write(p, "More\n").expect("write");
    }
    h.input_mut().hovered_files = more
        .iter()
        .map(|p| egui::HoveredFile {
            path: Some(p.clone()),
            ..Default::default()
        })
        .collect();
    h.event(Event::PointerMoved(target));
    settle(&mut h);
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files = more
        .iter()
        .map(|p| std::sync::Arc::new(OsFile(p.clone())) as _)
        .collect();
    h.step();
    settle(&mut h);
    let now = text(&mut h);
    assert!(
        now.contains("#include \"one.typ\"; #include \"two.typ\";"),
        "{now}"
    );
}

#[test]
fn several_os_files_on_the_editor_link_the_workspace_ones_and_open_the_rest() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    let welcome = fx.notes().join("Welcome.md");
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: welcome.clone(),
            new_tab: false,
            line: None,
        });
    settle(&mut h);
    let at = "# Welcome\n\nStart".len();
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab().expect("tab").id;
    let target = st.ui.editor.caret_rect(tab, at).expect("caret").center();
    let outside = fx.dir.path().join("outside.md");
    std::fs::write(&outside, "# Outside\n").expect("write");
    let files = [
        fx.journal().join("picture.png"),
        outside.clone(),
        fx.notes().join("Ideas.md"),
    ];
    h.event(Event::PointerMoved(target));
    h.input_mut().hovered_files = files
        .iter()
        .map(|p| egui::HoveredFile {
            path: Some(p.clone()),
            ..Default::default()
        })
        .collect();
    h.step();
    h.step();
    let ghost = h
        .state_mut()
        .app()
        .state
        .ui
        .editor
        .drop_ghost()
        .map(|g| g.2.to_string());
    assert_eq!(ghost.as_deref(), Some("![[picture.png]] [[Ideas]]"));
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files = files
        .iter()
        .map(|p| {
            std::sync::Arc::new(OsFile(p.clone()))
                as std::sync::Arc<dyn egui::DroppedFile + Send + Sync>
        })
        .collect();
    h.step();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(
        st.docs.get(&welcome).is_some_and(|d| d
            .text
            .starts_with("# Welcome\n\nStart![[picture.png]] [[Ideas]] with")),
        "both workspace files linked in one edit: {:?}",
        st.docs.get(&welcome).map(|d| d.text.clone())
    );
    assert!(
        st.tabs.tabs.iter().any(|t| t.path == outside),
        "the outside file opens"
    );
}

fn dialog_open(h: &mut H) -> bool {
    h.state_mut().app().state.dialogs.current.is_some()
}

#[test]
fn a_taken_name_dropped_on_the_tree_asks_and_the_choice_is_carried_out() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    let outside = fx.dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("mkdir");
    let src = outside.join("2024-01-02.md");
    std::fs::write(&src, "# Other day\n").expect("write");
    let there = fx.journal().join("2024-01-02.md");
    let before = std::fs::read_to_string(&there).expect("read");
    let row = |h: &mut H| {
        h.get_all_by_label("2024-01-02.md")
            .next()
            .expect("row")
            .rect()
            .center()
    };
    let at = row(&mut h);
    drop_at(&mut h, at, &src);
    let t0 = std::time::Instant::now();
    while !dialog_open(&mut h) && t0.elapsed() < Duration::from_secs(10) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    shot(&mut h, "tree_drop_name_taken");
    assert!(h.query_by_label("Always use this option").is_some());
    h.get_by_label("Rename").click();
    settle(&mut h);
    shot(&mut h, "tree_drop_name_taken_rename");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let second = fx.journal().join("2024-01-02 (2).md");
    wait_for(&mut h, &second);
    assert_eq!(
        std::fs::read_to_string(&second).expect("copied"),
        "# Other day\n"
    );
    assert_eq!(std::fs::read_to_string(&there).expect("kept"), before);
    let count = || std::fs::read_dir(fx.journal()).expect("dir").count();
    let files = count();
    let at = row(&mut h);
    drop_at(&mut h, at, &there);
    settle(&mut h);
    assert!(
        !dialog_open(&mut h),
        "a drop onto its own folder is no question"
    );
    assert_eq!(count(), files);
}
