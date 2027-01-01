use crate::common::*;
use egui::{Pos2, RawInput, Rect, vec2};
use egui_kittest::kittest::Queryable;
use iron_sheets::{App, AppOptions, command::Command};
use iron_sheets_core::config::{AppConfig, ThemePref};
use iron_sheets_core::paths::AppDirs;
use std::path::Path;
use std::time::{Duration, Instant};

fn create_big_folder(root: &Path, top_notes: usize, subdirs: usize, notes_per_subdir: usize) {
    std::fs::create_dir_all(root).expect("mkdir big root");
    for i in 0..top_notes {
        std::fs::write(root.join(format!("note_{i:04}.md")), "# Note\n").expect("write note");
    }
    for d in 0..subdirs {
        let sub = root.join(format!("sub_{d:03}"));
        std::fs::create_dir_all(&sub).expect("mkdir sub");
        for j in 0..notes_per_subdir {
            std::fs::write(sub.join(format!("item_{j}.md")), "# Sub\n").expect("write sub note");
        }
    }
}

#[test]
fn instant_startup_and_add_root_on_5000_files_200_subdirs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let big = dir.path().join("big_vault");
    create_big_folder(&big, 4000, 200, 5);

    let mut opts = AppOptions::new(AppDirs::at(&dir.path().join("home1")));
    opts.config = AppConfig {
        autosave_delay_ms: 50,
        ..AppConfig::default()
    };
    opts.paths = vec![big.clone()];
    opts.workspace = Some("big".into());

    let ctx = egui::Context::default();
    ctx.disable_accesskit();
    let t_new = Instant::now();
    let mut app = App::new(&ctx, opts);
    let app_new_ms = t_new.elapsed().as_secs_f64() * 1000.0;
    assert!(
        app.state.tree.dir_reads() <= 1,
        "at most the root may be read before Frame 1, got {}",
        app.state.tree.dir_reads()
    );

    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let t_f1 = Instant::now();
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    let frame1_ms = t_f1.elapsed().as_secs_f64() * 1000.0;

    assert!(
        app.state.tree.dir_reads() <= 2,
        "only root may be read lazily, got {}",
        app.state.tree.dir_reads()
    );

    let wait_start = Instant::now();
    while app.state.tree.has_pending_loads() {
        assert!(
            wait_start.elapsed() < Duration::from_secs(10),
            "tree load timeout"
        );
        std::thread::sleep(Duration::from_millis(1));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    }
    let rows = app.state.tree.rows();
    assert!(
        !rows.iter().any(|r| r.skeleton),
        "no skeleton rows after completion"
    );
    assert_eq!(
        rows.len(),
        1 + 4200,
        "all 4000 files + 200 subdirs under root"
    );
    assert!(
        (1..=2).contains(&app.state.tree.dir_reads()),
        "collapsed subdirs must NEVER be read: {}",
        app.state.tree.dir_reads()
    );

    let mut opts2 = AppOptions::new(AppDirs::at(&dir.path().join("home2")));
    opts2.config = AppConfig {
        autosave_delay_ms: 50,
        ..AppConfig::default()
    };
    opts2.workspace = Some("addroot".into());
    let mut h = harness(opts2);
    h.state_mut().app().state.tree.set_async_paused(true);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::AddRoot(big));
    let t_add = Instant::now();
    h.step();
    let add_root_frame_ms = t_add.elapsed().as_secs_f64() * 1000.0;
    {
        let st = &mut h.state_mut().app().state;
        assert!(
            st.tree.has_pending_loads(),
            "AddRoot must load asynchronously"
        );
        assert!(
            st.tree.rows().iter().any(|r| r.skeleton),
            "skeleton rows visible immediately on AddRoot"
        );
    }
    h.state_mut().app().state.tree.set_async_paused(false);
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(!st.tree.has_pending_loads());
    assert_eq!(st.tree.rows().len(), 1 + 4200);
    assert!(
        (1..=2).contains(&st.tree.dir_reads()),
        "AddRoot expands only the new root; subdirs stay lazy"
    );

    eprintln!(
        "BIG_FOLDER_UX 5000-file/200-subdir: App::new={app_new_ms:.2} ms, Frame1={frame1_ms:.2} ms, AddRoot+Frame={add_root_frame_ms:.2} ms"
    );
    assert!(
        frame1_ms < 250.0,
        "Frame 1 blocked UI thread: {frame1_ms:.2} ms"
    );
    assert!(
        add_root_frame_ms < 250.0,
        "AddRoot frame blocked UI thread: {add_root_frame_ms:.2} ms"
    );
}

#[test]
fn skeleton_ui_visual_verification_and_screenshot() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes(), fx.journal()]);
    o.config.theme = ThemePref::Dark;
    o.config.sidebar_width = 270.0;
    let mut h = harness(o);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);

    h.state_mut().app().state.tree.set_async_paused(true);
    h.get_by_label("Projects").click();
    h.step();
    h.step();

    {
        let st = &mut h.state_mut().app().state;
        assert!(
            st.tree.has_pending_loads(),
            "Projects load is pending while paused"
        );
        let skel_count = st.tree.rows().iter().filter(|r| r.skeleton).count();
        assert_eq!(
            skel_count, 3,
            "three skeleton placeholder rows shown under Projects"
        );
        let rec = iron_sheets::theme::recorded_rows(&h.ctx, "files");
        assert!(
            !rec.iter().any(|(name, _)| name.is_empty()),
            "skeleton rows must not emit recorded row entries"
        );
    }

    let shot_path = shot(&mut h, "skeleton-loading");
    assert!(
        shot_path.exists(),
        "screenshot written to {}",
        shot_path.display()
    );

    h.state_mut().app().state.tree.set_async_paused(false);
    settle(&mut h);
    {
        let st = &mut h.state_mut().app().state;
        assert!(!st.tree.has_pending_loads());
        assert_eq!(st.tree.rows().iter().filter(|r| r.skeleton).count(), 0);
    }
    h.get_by_label("Plan.md");
    h.get_by_label("Tasks.md");

    {
        let st = &mut h.state_mut().app().state;
        st.config.theme = ThemePref::Light;
        st.tree.set_async_paused(true);
    }
    h.get_by_label("Archive").click();
    h.step();
    h.step();
    assert_eq!(
        h.state_mut()
            .app()
            .state
            .tree
            .rows()
            .iter()
            .filter(|r| r.skeleton)
            .count(),
        3
    );
    let _ = shot(&mut h, "skeleton-loading-light");
    h.state_mut().app().state.tree.set_async_paused(false);
    settle(&mut h);
}

#[test]
fn priority_order_lazy_loading_and_stale_while_revalidate() {
    let fx = Fx::new();
    for i in 0..10 {
        let sub = fx.notes().join(format!("Collapsed_{i:02}"));
        std::fs::create_dir_all(&sub).expect("mkdir");
        std::fs::write(sub.join("hidden_child.md"), "# c\n").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);

    let reads = h.state_mut().app().state.tree.dir_reads();
    let collapsed_unread = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let tree = &h.state_mut().app().state.tree;
        !tree
            .loaded_files()
            .any(|e| e.path.ends_with("hidden_child.md"))
    };
    assert!(collapsed_unread(&mut h), "only the 2 roots were read");

    std::fs::write(fx.notes().join("FreshNote.md"), "# Fresh\n").expect("write fresh");
    h.state_mut().app().state.tree.set_async_paused(true);
    h.state_mut().app().state.tree.invalidate(&fx.notes());
    h.step();
    h.step();
    {
        let st = &mut h.state_mut().app().state;
        assert!(st.tree.has_pending_loads(), "refresh queued");
        assert!(
            !st.tree.rows().iter().any(|r| r.skeleton),
            "stale-while-revalidate must NOT flash skeleton rows"
        );
    }
    h.get_by_label("Welcome.md");
    h.get_by_label("Ideas.md");

    h.state_mut().app().state.tree.set_async_paused(false);
    settle(&mut h);
    h.get_by_label("FreshNote.md");
    assert!(
        h.state_mut().app().state.tree.dir_reads() > reads,
        "the invalidated root was read again"
    );
    assert!(collapsed_unread(&mut h), "collapsed subdirs untouched");

    h.state_mut()
        .app()
        .state
        .tree
        .set_expanded(&fx.notes().join("Collapsed_00"), true);
    settle(&mut h);
    assert!(!collapsed_unread(&mut h), "an expanded one is read");
    h.state_mut().app().on_quit();

    let mut o2 = fx.opts(vec![]);
    o2.workspace = Some("test".into());
    let mut h2 = harness(o2);
    let reads = h2.state_mut().app().state.tree.dir_reads();
    assert!(
        reads <= 6,
        "only roots + restored Collapsed_00 may be read, each twice at most, got {reads}"
    );
    for i in 1..=9 {
        assert!(
            !h2.state_mut()
                .app()
                .state
                .tree
                .is_expanded(&fx.notes().join(format!("Collapsed_{i:02}"))),
            "Collapsed_{i:02} must remain collapsed and unread"
        );
    }
    h2.get_by_label("hidden_child.md");
}

#[test]
fn non_blocking_frame1_open_of_multi_mb_note_and_editor_skeleton() {
    let fx = Fx::new();
    let big_path = fx.notes().join("Huge.md");
    let mut big_text = String::with_capacity(4 * 1024 * 1024);
    for i in 0..45_000 {
        big_text.push_str(&format!(
            "# Heading {i}\n\nParagraph {i} with enough words to build a 4 MB Markdown file.\n\n"
        ));
    }
    std::fs::write(&big_path, &big_text).expect("write 4 MB note");

    {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: big_path.clone(),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        h.state_mut().app().on_quit();
    }

    let mut o1 = fx.opts(vec![]);
    o1.workspace = Some("test".into());
    let ctx = egui::Context::default();
    ctx.disable_accesskit();
    let t_new = Instant::now();
    let mut app = App::new(&ctx, o1);
    let app_new_ms = t_new.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(
        app.state.docs.loads, 0,
        "zero document disk reads before Frame 1"
    );
    assert_eq!(app.state.docs.len(), 0);

    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let t_f1 = Instant::now();
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    let frame1_ms = t_f1.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "BIG_NOTE_FRAME1 4MB async open: App::new={app_new_ms:.2} ms, Frame1={frame1_ms:.2} ms"
    );
    assert!(
        frame1_ms < 200.0,
        "Frame 1 blocked on 4 MB file load: {frame1_ms:.2} ms"
    );

    let wait_start = Instant::now();
    while app.state.is_active_tab_loading() || app.state.tree.has_pending_loads() {
        assert!(
            wait_start.elapsed() < Duration::from_secs(10),
            "timeout waiting for 4 MB async open"
        );
        std::thread::sleep(Duration::from_millis(1));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    }
    assert_eq!(app.state.docs.loads, 1);
    assert_eq!(
        app.state.docs.get(&big_path).expect("loaded").text.len(),
        big_text.len()
    );
    drop(app);

    let small_path = fx.notes().join("Welcome.md");
    {
        let store = iron_sheets_core::workspace::WorkspaceStore::new(&fx.dirs());
        let mut ws = store.load("test").expect("ws");
        ws.session.tabs = vec![
            iron_sheets_core::workspace::TabState {
                path: small_path,
                ..Default::default()
            },
            iron_sheets_core::workspace::TabState {
                path: big_path.clone(),
                ..Default::default()
            },
        ];
        ws.session.active = Some(0);
        ws.name = "skeleton".into();
        let _ = store.save(&ws);
    }
    for (theme, shot_name) in [
        (ThemePref::Dark, "editor-skeleton-dark"),
        (ThemePref::Light, "editor-skeleton-light"),
    ] {
        let mut o2 = fx.opts(vec![]);
        o2.workspace = Some("skeleton".into());
        o2.config.theme = theme;
        o2.config.animations = false;
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(1100.0, 720.0))
            .with_step_dt(0.25)
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, slot: &mut Slot| {
                    if slot.app.is_none()
                        && let Some(o) = slot.opts.take()
                    {
                        let mut a = App::new(ui.ctx(), o);
                        a.state.docs.prefetch.set_open_paused(true);
                        a.state.tabs.active = Some(1);
                        slot.app = Some(a);
                    }
                    if let Some(a) = slot.app.as_mut() {
                        a.frame(ui);
                    }
                },
                Slot {
                    opts: Some(o2),
                    app: None,
                    host: None,
                },
            );
        h.step();
        h.step();
        h.step();
        {
            let st = &h.state_mut().app().state;
            assert!(
                st.is_active_tab_loading(),
                "active tab still loading while open worker paused"
            );
            assert!(st.docs.get(&big_path).is_none());
            assert!(
                st.status.current().is_none(),
                "no error shown while loading"
            );
        }
        let shot_path = shot(&mut h, shot_name);
        assert!(shot_path.exists());

        h.state_mut()
            .app()
            .state
            .docs
            .prefetch
            .set_open_paused(false);
        settle(&mut h);
        let st = &h.state_mut().app().state;
        assert!(!st.is_active_tab_loading());
        assert_eq!(
            st.docs.get(&big_path).expect("doc installed").text.len(),
            big_text.len()
        );
    }

    let bin_path = fx.notes().join("Bad.md");
    std::fs::write(&bin_path, b"not\0text").expect("write binary");
    {
        let store = iron_sheets_core::workspace::WorkspaceStore::new(&fx.dirs());
        let mut ws = store.load("test").expect("ws");
        ws.session.tabs.push(iron_sheets_core::workspace::TabState {
            path: bin_path.clone(),
            ..Default::default()
        });
        ws.session.active = Some(ws.session.tabs.len() - 1);
        let _ = store.save(&ws);
    }
    let mut o3 = fx.opts(vec![]);
    o3.workspace = Some("test".into());
    let mut h3 = harness(o3);
    let st = &h3.state_mut().app().state;
    assert!(
        st.tabs
            .tabs
            .iter()
            .any(|t| t.path == bin_path && t.load_error.is_some()),
        "broken tab stays with its reason"
    );
    assert!(
        st.status
            .msgs
            .iter()
            .any(|m| m.error && m.text.contains("binary file, not opened"))
    );
}

#[test]
fn warm_restart_renders_cached_tree_on_frame1_and_reconciles() {
    let dir = tempfile::tempdir().expect("tempdir");
    let big = dir.path().join("warm_vault");
    create_big_folder(&big, 3000, 100, 5);
    let dirs = AppDirs::at(&dir.path().join("home"));

    {
        let mut opts = AppOptions::new(dirs.clone());
        opts.config = AppConfig {
            autosave_delay_ms: 50,
            ..AppConfig::default()
        };
        opts.paths = vec![big.clone()];
        opts.workspace = Some("warm_big".into());
        let mut h = harness(opts);
        h.state_mut()
            .app()
            .state
            .tree
            .set_expanded(&big.join("sub_000"), true);
        settle(&mut h);
        assert_eq!(h.state_mut().app().state.tree.rows().len(), 1 + 3100 + 5);
        h.state_mut().app().on_quit();
    }
    let store = iron_sheets_core::workspace::WorkspaceStore::new(&dirs);
    assert!(
        store.tree_cache_file("warm_big").exists(),
        "tree-<slug>.bin persisted on quit"
    );

    std::fs::remove_file(big.join("note_0000.md")).expect("remove note_0000");
    std::fs::write(big.join("ExternalAdded.md"), "# External\n").expect("write external note");

    let mut opts2 = AppOptions::new(dirs);
    opts2.config = AppConfig {
        autosave_delay_ms: 50,
        ..AppConfig::default()
    };
    opts2.workspace = Some("warm_big".into());
    let ctx = egui::Context::default();
    ctx.disable_accesskit();
    let t_new = Instant::now();
    let mut app = App::new(&ctx, opts2);
    let app_new_ms = t_new.elapsed().as_secs_f64() * 1000.0;
    app.state.tree.set_async_paused(true);

    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let t_f1 = Instant::now();
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    let frame1_ms = t_f1.elapsed().as_secs_f64() * 1000.0;

    {
        let rows = app.state.tree.rows();
        assert!(
            !rows.iter().any(|r| r.skeleton),
            "Frame 1 warm restart must emit ZERO skeleton rows"
        );
        assert_eq!(
            rows.len(),
            1 + 3100 + 5,
            "Frame 1 immediately renders all cached rows including nested sub_000"
        );
        assert!(rows.iter().any(|r| r.entry.name == "item_0.md"));
        assert!(
            rows.iter().any(|r| r.entry.name == "note_0000.md"),
            "cached snapshot visible before revalidation runs"
        );
    }

    app.state.tree.set_async_paused(false);
    let wait_start = Instant::now();
    while app.state.tree.has_pending_loads() {
        assert!(
            wait_start.elapsed() < Duration::from_secs(10),
            "tree revalidation timeout"
        );
        std::thread::sleep(Duration::from_millis(1));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    }
    let rows = app.state.tree.rows();
    assert!(!rows.iter().any(|r| r.skeleton));
    assert!(
        rows.iter().any(|r| r.entry.name == "ExternalAdded.md"),
        "added file reconciled"
    );
    assert!(
        !rows.iter().any(|r| r.entry.name == "note_0000.md"),
        "deleted file reconciled"
    );
    eprintln!("WARM_RESTART 3500-file: App::new={app_new_ms:.2} ms, Frame1={frame1_ms:.2} ms");
    assert!(
        frame1_ms < 250.0,
        "Warm Frame 1 blocked UI thread: {frame1_ms:.2} ms"
    );
}

#[test]
fn early_startup_kicks_off_active_tab_before_frame1() {
    let fx = Fx::new();
    let big_path = fx.notes().join("BigStart.md");
    let mut big_text = String::with_capacity(2 * 1024 * 1024);
    for i in 0..22_000 {
        big_text.push_str(&format!(
            "# Heading {i}\n\nParagraph {i} for early startup active-tab kickoff.\n\n"
        ));
    }
    std::fs::write(&big_path, &big_text).expect("write note");

    {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: big_path.clone(),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        h.state_mut().app().on_quit();
    }

    let mut o = fx.opts(vec![]);
    o.workspace = Some("test".into());
    let ctx = egui::Context::default();
    ctx.disable_accesskit();
    let mut app = App::new(&ctx, o);
    assert_eq!(
        app.state.docs.loads, 0,
        "no synchronous doc read in App::new"
    );

    app.state.docs.prefetch.wait_idle(Duration::from_secs(30));

    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 720.0))),
        predicted_dt: 1.0 / 60.0,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();

    assert!(
        !app.state.is_active_tab_loading(),
        "active tab installed immediately on Frame 1 from early kickoff"
    );
    assert_eq!(
        app.state
            .docs
            .get(&big_path)
            .expect("doc installed on Frame 1")
            .text
            .len(),
        big_text.len()
    );
}
