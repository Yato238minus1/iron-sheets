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
    assert_eq!(
        h.state_mut().app().state.tabs.active_path(),
        Some(src.as_path()),
        "a drop outside the tree still opens the file"
    );
    assert!(!fx.journal().join("Dropped (3).md").exists());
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
        st.docs
            .get(&welcome)
            .is_some_and(|d| d.text.starts_with("# Welcome\n\nStart![[picture.png]] with")),
        "linked at the ghost"
    );
    assert_eq!(st.tabs.tabs.len(), tabs, "not opened as a tab");
    let outside = fx.dir.path().join("outside.md");
    std::fs::write(&outside, "# Outside\n").expect("write");
    hover(&mut h, target, &outside);
    assert!(h.state_mut().app().state.ui.editor.drop_ghost().is_none());
    drop_at(&mut h, target, &outside);
    assert_eq!(
        h.state_mut().app().state.active_path(),
        Some(outside),
        "a file outside the workspace still opens"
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
        .map(|p| std::sync::Arc::new(OsFile(p.clone())) as std::sync::Arc<dyn egui::DroppedFile + Send + Sync>)
        .collect();
    h.step();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(
        st.docs.get(&welcome).is_some_and(|d| d
            .text
            .starts_with("# Welcome\n\nStart![[picture.png]] [[Ideas]] with")),
        "both workspace files linked in one edit: {:?}", st.docs.get(&welcome).map(|d| d.text.clone())
    );
    assert!(
        st.tabs.tabs.iter().any(|t| t.path == outside),
        "the outside file opens"
    );
}
