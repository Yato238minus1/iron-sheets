use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::core::dialogs::Dialog;
use iron_sheets::core::sidebar::links_model::LinkRow;
use iron_sheets::state::{AppState, SidebarView};
use std::path::Path;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;
const FOLDERS: usize = 40;
const PER_FOLDER: usize = 50;
const ROW_BOUND: usize = 60;

fn fixture() -> Fx {
    let fx = Fx::new();
    for d in 0..FOLDERS {
        let dir = fx.notes().join("big").join(format!("d{d:02}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for i in 0..PER_FOLDER {
            let n = d * PER_FOLDER + i;
            std::fs::write(
                dir.join(format!("n{n:04}.md")),
                format!("# Note {n}\n\nthe needle one\nplain\nthe needle two\nneedle three\n"),
            )
            .expect("write");
        }
    }
    fx
}

fn scroll(
    h: &mut H,
    at: egui::Pos2,
    dy: f32,
    steps: usize,
    rows: impl Fn(&mut H) -> usize,
) -> (usize, Duration) {
    h.event(Event::PointerMoved(at));
    h.step();
    let (mut max_rows, mut max_t) = (0, Duration::ZERO);
    for _ in 0..steps {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, dy),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        let t = Instant::now();
        h.step();
        max_t = max_t.max(t.elapsed());
        max_rows = max_rows.max(rows(h));
    }
    (max_rows, max_t)
}

#[test]
fn file_tree_lays_out_only_visible_rows() {
    let fx = fixture();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    {
        let st = &mut h.state_mut().app().state;
        let big = fx.notes().join("big");
        st.tree.set_expanded(&big, true);
    }
    settle(&mut h);
    {
        let st = &mut h.state_mut().app().state;
        for d in 0..FOLDERS {
            st.tree
                .set_expanded(&fx.notes().join("big").join(format!("d{d:02}")), true);
        }
    }
    settle(&mut h);
    let total = h.state_mut().app().state.tree.rows().len();
    assert!(
        total > FOLDERS * PER_FOLDER,
        "all folders expanded: {total} rows"
    );
    let at = egui::pos2(120.0, 400.0);
    let tree_rows = |h: &mut H| h.state_mut().app().state.ui.files.visible_rows();
    let (r1, t1) = scroll(&mut h, at, -900.0, 60, tree_rows);
    assert!(
        h.query_by_label("n0000.md").is_none(),
        "the tree scrolled down"
    );
    shot(&mut h, "lists-tree-middle");
    let (r2, t2) = scroll(&mut h, at, -900.0, 60, tree_rows);
    let (r3, t3) = scroll(&mut h, at, 3000.0, 40, tree_rows);
    let (rows, worst) = (r1.max(r2).max(r3), t1.max(t2).max(t3));
    eprintln!(
        "LISTS tree: {total} rows, max rows laid out per frame {rows}, slowest step {:.2} ms",
        worst.as_secs_f64() * 1e3
    );
    assert!(
        (10..=ROW_BOUND).contains(&rows),
        "rows per frame {rows} of {total}"
    );
    assert!(worst < Duration::from_millis(500), "worst step {worst:?}");
    scroll(&mut h, at, -60_000.0, 5, tree_rows);
    h.get_by_label("n1999.md");
    shot(&mut h, "lists-tree-end");
}

#[test]
fn search_results_are_virtualized_and_survive_opening_a_hit() {
    let fx = fixture();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::GlobalSearch {
            query: Some("needle".into()),
        });
    let start = Instant::now();
    loop {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
        let m = &h.state_mut().app().state.ui.search.model;
        if (m.status_finished() && m.counts().0 > 0) || start.elapsed() > Duration::from_secs(30) {
            break;
        }
    }
    let (hits, files, n_rows) = {
        let m = &h.state_mut().app().state.ui.search.model;
        (m.counts().0, m.counts().1, m.rows().len())
    };
    eprintln!(
        "LISTS search: {hits} hits in {files} files, {n_rows} rows, finished in {:.0} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    assert!(
        hits >= iron_sheets_app_core::sidebar::search_model::MAX_HITS,
        "the cap is hit: {hits}"
    );
    assert!(n_rows > 1000);
    shot(&mut h, "lists-search-top");
    let at = egui::pos2(120.0, 400.0);
    let painted = |h: &mut H| h.state_mut().app().state.ui.search.painted_rows;
    let (r1, t1) = scroll(&mut h, at, -900.0, 60, painted);
    shot(&mut h, "lists-search-middle");
    let (r2, t2) = scroll(&mut h, at, 900.0, 60, painted);
    let (rows, worst) = (r1.max(r2), t1.max(t2));
    eprintln!(
        "LISTS search: max rows laid out per frame {rows} of {n_rows}, slowest step {:.2} ms",
        worst.as_secs_f64() * 1e3
    );
    assert!((10..=ROW_BOUND).contains(&rows), "rows per frame {rows}");
    assert!(worst < Duration::from_millis(500), "worst frame {worst:?}");

    let cmd = {
        let m = &mut h.state_mut().app().state.ui.search.model;
        m.set_selected(Some(1));
        m.open_row(1, false)
    };
    h.state_mut().app().state.commands.extend(cmd);
    settle(&mut h);
    assert!(
        h.state_mut()
            .app()
            .state
            .tabs
            .active_path()
            .is_some_and(|p| p.starts_with(fx.notes().join("big"))),
        "the hit opened"
    );
    for v in [SidebarView::Files, SidebarView::Search] {
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetSidebarView(v));
        settle(&mut h);
    }
    let m = &h.state_mut().app().state.ui.search.model;
    assert_eq!(m.query, "needle");
    assert_eq!(
        (m.counts().0, m.rows().len()),
        (hits, n_rows),
        "results kept"
    );
    assert_eq!(m.selected(), Some(1), "selection kept");
    shot(&mut h, "lists-search-after-open");
}

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn open(h: &mut H, path: &Path) {
    st(h).commands.push(Command::OpenPath {
        path: path.into(),
        new_tab: false,
        line: None,
    });
    settle(h);
}

fn in_view(h: &H, role: Role, label: &str) -> bool {
    let row = h.query_by_role_and_label(role, label);
    row.is_some_and(|n| h.ctx.content_rect().contains_rect(n.rect()))
}

fn with_400_notes() -> Fx {
    let fx = Fx::new();
    let many = fx.notes().join("many");
    std::fs::create_dir(&many).expect("mkdir");
    for n in 0..400 {
        std::fs::write(
            many.join(format!("n{n:03}.md")),
            format!("[[Target]]\n#t{n:03}\n"),
        )
        .expect("write");
    }
    let headings: String = (0..400).map(|n| format!("## Part {n}\n\n")).collect();
    std::fs::write(fx.notes().join("Target.md"), headings).expect("write");
    fx
}

#[test]
fn a_note_deep_in_a_long_folder_is_revealed_and_the_arrow_keys_stay_on_their_row() {
    let fx = with_400_notes();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open(&mut h, &fx.notes().join("many/n300.md"));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::R);
    settle(&mut h);
    shot(&mut h, "long_tree_reveal");
    assert!(
        in_view(&h, Role::TreeItem, "n300.md"),
        "the revealed row is on screen"
    );
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    for _ in 0..50 {
        h.key_press(Key::ArrowDown);
        settle(&mut h);
    }
    assert!(in_view(&h, Role::TreeItem, "n350.md"));
    let focused = h.get_by_role_and_label(Role::TreeItem, "n350.md");
    assert!(
        focused.is_focused(),
        "the keyboard is on the row it reached"
    );
}

#[test]
fn the_end_key_shows_the_last_row_of_a_long_outline_and_link_list() {
    let fx = with_400_notes();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let idle = st(&mut h)
        .indexer
        .wait_idle(std::time::Duration::from_secs(20));
    assert!(idle, "indexed");
    open(&mut h, &fx.notes().join("Target.md"));
    for view in [SidebarView::Outline, SidebarView::Links, SidebarView::Tags] {
        st(&mut h).commands.push(Command::SetSidebarView(view));
        wait_background_idle(&mut h);
        let begun = Instant::now();
        while st(&mut h).ui.links.model.is_pending() {
            assert!(begun.elapsed() < Duration::from_secs(20), "links found");
            std::thread::sleep(Duration::from_millis(2));
            h.step();
        }
        st(&mut h).focus_sidebar = true;
        settle(&mut h);
        h.key_press(Key::End);
        settle(&mut h);
        if view == SidebarView::Tags {
            assert!(in_view(&h, Role::Button, "#t399 (1)"), "last tag");
            continue;
        }
        let links = &st(&mut h).ui.links;
        let last = match links.selected().map(|i| &links.model.rows()[i]) {
            Some(LinkRow::Back { text, .. }) => text.clone(),
            _ => "Part 399".into(),
        };
        assert_eq!(view == SidebarView::Links, last != "Part 399");
        assert!(in_view(&h, Role::Button, &last), "{last} is on screen");
    }
}

#[test]
fn the_folder_browser_shows_the_last_of_many_folders() {
    let fx = Fx::new();
    for n in 0..200 {
        std::fs::create_dir_all(fx.notes().join(format!("sub{n:03}"))).expect("mkdir");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).dialogs.current = Some(Dialog::FolderBrowser {
        dir: fx.notes(),
        path_text: String::new(),
        error: None,
        listing: None,
    });
    settle(&mut h);
    h.key_press(Key::ArrowUp);
    settle(&mut h);
    assert!(
        in_view(&h, Role::Button, "sub199"),
        "Up in the path field goes to the end"
    );
    h.key_press(Key::Home);
    settle(&mut h);
    h.key_press(Key::End);
    settle(&mut h);
    assert!(in_view(&h, Role::Button, "sub199"), "End goes to the end");
}

#[test]
fn files_added_or_removed_outside_leave_the_rows_in_view_where_they_are() {
    use iron_sheets_core::watch::FsEvent;
    let fx = with_400_notes();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).watcher = None;
    let many = fx.notes().join("many");
    let y = |h: &H| row_y(h, "n300.md");
    st(&mut h)
        .commands
        .push(Command::RevealInTree(many.join("n300.md")));
    settle(&mut h);
    let before = y(&h);
    let new: Vec<_> = (0..100).map(|n| many.join(format!("a{n:03}.md"))).collect();
    for p in &new {
        std::fs::write(p, "new\n").expect("write");
    }
    let changed = new.iter().cloned().map(FsEvent::Changed).collect();
    iron_sheets::App::handle_fs(st(&mut h), changed);
    settle(&mut h);
    assert_eq!(st(&mut h).tree.rows().len(), 8 + 400 + 100, "listed");
    assert!((y(&h) - before).abs() < 1.0, "{} {before}", y(&h));
    for p in &new {
        std::fs::remove_file(p).expect("remove");
    }
    let removed = new.into_iter().map(FsEvent::Removed).collect();
    iron_sheets::App::handle_fs(st(&mut h), removed);
    settle(&mut h);
    assert!((y(&h) - before).abs() < 1.0, "{} {before}", y(&h));
}

fn reveal(h: &mut H, path: &Path) {
    st(h).commands.push(Command::RevealInTree(path.into()));
    settle(h);
}

fn outside(h: &mut H, events: Vec<iron_sheets_core::watch::FsEvent>) {
    iron_sheets::App::handle_fs(st(h), events);
    settle(h);
}

fn row_y(h: &H, name: &str) -> f32 {
    h.get_by_role_and_label(Role::TreeItem, name).rect().top()
}

fn top_row(h: &H) -> String {
    let rows = h.get_all_by_role(Role::TreeItem);
    let top = rows.min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    top.and_then(|n| n.accesskit_node().label()).expect("a row")
}

#[test]
fn a_file_in_a_closed_folder_above_the_view_is_revealed() {
    let fx = with_400_notes();
    let above = fx.notes().join("abig");
    std::fs::create_dir(&above).expect("mkdir");
    for n in 0..600 {
        std::fs::write(above.join(format!("b{n:03}.md")), "").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for listed in [false, true] {
        reveal(&mut h, &fx.notes().join("many/n300.md"));
        assert!(in_view(&h, Role::TreeItem, "n300.md"));
        reveal(&mut h, &above.join("b308.md"));
        assert!(
            in_view(&h, Role::TreeItem, "b308.md"),
            "folder listed before: {listed}"
        );
        st(&mut h).tree.set_expanded(&above, false);
        settle(&mut h);
    }
}

#[test]
fn a_new_note_directly_above_the_view_is_revealed() {
    use iron_sheets_core::watch::FsEvent;
    let fx = with_400_notes();
    let many = fx.notes().join("many");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).watcher = None;
    reveal(&mut h, &many.join("n300.md"));
    assert_eq!(top_row(&h), "n297.md");
    let new = many.join("n296x.md");
    std::fs::write(&new, "").expect("write");
    st(&mut h).commands.push(Command::RevealInTree(new.clone()));
    outside(&mut h, vec![FsEvent::Changed(new)]);
    assert!(in_view(&h, Role::TreeItem, "n296x.md"));
}

#[test]
fn a_folder_shown_under_two_roots_keeps_the_copy_in_view() {
    use iron_sheets_core::watch::FsEvent;
    let fx = with_400_notes();
    let many = fx.notes().join("many");
    let mut h = harness(fx.opts(vec![fx.notes(), many.clone()]));
    st(&mut h).watcher = None;
    st(&mut h).tree.set_expanded(&many, true);
    settle(&mut h);
    reveal(&mut h, &many.join("n300.md"));
    let shown = st(&mut h).tree.rows().iter();
    assert_eq!(shown.filter(|r| r.entry.name == "n300.md").count(), 2);
    let before = (row_y(&h, "n300.md"), scroll_y(&mut h));
    let new = fx.notes().join("another.md");
    std::fs::write(&new, "").expect("write");
    outside(&mut h, vec![FsEvent::Changed(new)]);
    assert!((row_y(&h, "n300.md") - before.0).abs() < 1.0);
    let moved = scroll_y(&mut h) - before.1;
    assert!((1.0..60.0).contains(&moved), "one row down: {moved}");
}

fn scroll_y(h: &mut H) -> f32 {
    st(h).ui.files.scroll_y()
}

#[test]
fn the_view_stays_when_its_top_row_is_saved_or_deleted_outside() {
    use iron_sheets_core::tree::{SortKey, TreeSort};
    use iron_sheets_core::watch::FsEvent;
    let fx = with_400_notes();
    let many = fx.notes().join("many");
    let old = std::time::SystemTime::now() - Duration::from_secs(100_000);
    let set = |p: &Path, t| {
        let f = std::fs::File::options().append(true).open(p).expect("open");
        f.set_modified(t).expect("time");
    };
    for n in 0..400 {
        let p = many.join(format!("n{n:03}.md"));
        set(&p, old + Duration::from_secs(n * 10));
    }
    for desc in [false, true] {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        st(&mut h).watcher = None;
        let key = SortKey::Modified;
        st(&mut h)
            .commands
            .push(Command::SetTreeSort(TreeSort { key, desc }));
        reveal(&mut h, &many.join("n200.md"));
        let before = row_y(&h, "n200.md");
        let top = many.join(top_row(&h));
        set(&top, old + Duration::from_secs(50_000));
        outside(&mut h, vec![FsEvent::Changed(top.clone())]);
        assert_ne!(top_row(&h), top.file_name().unwrap().to_string_lossy());
        assert!((row_y(&h, "n200.md") - before).abs() < 1.0, "saved, {desc}");
        let top = many.join(top_row(&h));
        std::fs::remove_file(&top).expect("remove");
        outside(&mut h, vec![FsEvent::Removed(top)]);
        assert!(
            (row_y(&h, "n200.md") - before).abs() < 1.0,
            "deleted, {desc}"
        );
    }
}

#[test]
fn opening_and_closing_a_folder_leaves_it_where_it_was_clicked() {
    let fx = Fx::new();
    for n in 0..100 {
        std::fs::create_dir(fx.notes().join(format!("d{n:02}"))).expect("mkdir");
    }
    for n in 0..100 {
        std::fs::write(fx.notes().join(format!("d50/n{n:02}.md")), "").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    reveal(&mut h, &fx.notes().join("d50"));
    let before = row_y(&h, "d50");
    for _ in 0..2 {
        let rows = st(&mut h).tree.rows().len();
        h.get_by_role_and_label(Role::TreeItem, "d50").click();
        settle(&mut h);
        for _ in 0..30 {
            h.step();
        }
        assert_eq!(st(&mut h).tree.rows().len().abs_diff(rows), 100);
        assert!((row_y(&h, "d50") - before).abs() < 1.0);
    }
}

#[test]
fn the_palette_keeps_the_selected_command_in_view() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::CommandPalette);
    settle(&mut h);
    h.event(Event::Text("n".into()));
    settle(&mut h);
    let n = st(&mut h).palette.rows().len();
    assert!(n > 50, "{n}");
    for (key, times) in [(Key::ArrowDown, 45), (Key::ArrowUp, 40)] {
        for _ in 0..times {
            h.key_press(key);
            h.step();
            h.step();
            let p = &st(&mut h).palette;
            let (at, name) = (p.selected(), p.rows()[p.selected()].name.clone());
            let mut selected = h.query_all_by(|n| {
                n.toggled() == Some(egui::accesskit::Toggled::True)
                    && n.label().as_ref() == Some(&name)
            });
            assert!(selected.next().is_some(), "{at}: {name} is not drawn");
        }
    }
}

#[test]
fn the_end_key_does_not_spring_back() {
    let fx = with_400_notes();
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 1.0 / 60.0);
    open(&mut h, &fx.notes().join("Target.md"));
    st(&mut h).focus_sidebar = true;
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    h.key_press(Key::End);
    h.step();
    h.step();
    let y = |h: &H| h.get_by_role_and_label(Role::Button, "Part 399").rect();
    let first = y(&h);
    for frame in 0..20 {
        h.step();
        assert_eq!(y(&h), first, "frame {frame}");
    }
}

fn set_time(p: &Path, secs: u64) {
    let t = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + secs);
    let f = std::fs::File::options().append(true).open(p).expect("open");
    f.set_modified(t).expect("time");
}

#[test]
fn a_sync_of_many_files_sorted_by_newest_leaves_the_view() {
    use iron_sheets_core::tree::{SortKey, TreeSort};
    use iron_sheets_core::watch::FsEvent;
    let fx = with_400_notes();
    let note = |n: u64| fx.notes().join(format!("many/n{n:03}.md"));
    for n in 0..400 {
        set_time(&note(n), 10_000 - n * 10);
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).watcher = None;
    let (key, desc) = (SortKey::Modified, true);
    let sort = Command::SetTreeSort(TreeSort { key, desc });
    st(&mut h).commands.push(sort);
    reveal(&mut h, &note(60));
    let before = row_y(&h, "n060.md");
    assert!(in_view(&h, Role::TreeItem, "n064.md"));
    let synced: Vec<_> = (300..319).chain([64]).collect();
    for (i, n) in synced.iter().enumerate() {
        set_time(&note(*n), 20_000 + i as u64);
    }
    let changed = synced.iter().map(|n| FsEvent::Changed(note(*n)));
    outside(&mut h, changed.collect());
    assert!((row_y(&h, "n060.md") - before).abs() < 1.0);
}

#[test]
fn files_above_two_copies_of_a_folder_leave_the_copy_in_view() {
    use iron_sheets_core::watch::FsEvent;
    let fx = Fx::new();
    let sub = fx.notes().join("sub");
    std::fs::create_dir(&sub).expect("mkdir");
    for n in 0..60 {
        std::fs::write(sub.join(format!("s{n:02}.md")), "").expect("write");
    }
    let mut h = harness(fx.opts(vec![fx.notes(), sub.clone()]));
    st(&mut h).watcher = None;
    st(&mut h).tree.set_expanded(&sub, true);
    settle(&mut h);
    reveal(&mut h, &sub.join("s30.md"));
    let copies = st(&mut h).tree.rows().iter().enumerate();
    let copies = copies.filter(|(_, r)| r.entry.name == "s30.md");
    let copies: Vec<usize> = copies.map(|(i, _)| i).collect();
    assert_eq!(copies.len(), 2);
    let pitch = row_y(&h, "s31.md") - row_y(&h, "s30.md");
    let over = h.get_by_role_and_label(Role::TreeItem, "s30.md").rect();
    h.event(Event::PointerMoved(over.center()));
    let second = copies[1] as f32 * pitch;
    while scroll_y(&mut h) + 150.0 < second {
        let was = scroll_y(&mut h);
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -50.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        settle(&mut h);
        assert!(
            scroll_y(&mut h) > was,
            "the second copy is at {second}, not {was}"
        );
    }
    let before = (row_y(&h, "s30.md"), scroll_y(&mut h));
    let new: Vec<_> = (0..50)
        .map(|n| fx.notes().join(format!("a{n:02}")))
        .collect();
    for p in &new {
        std::fs::create_dir(p).expect("mkdir");
    }
    outside(&mut h, new.into_iter().map(FsEvent::Changed).collect());
    assert!((row_y(&h, "s30.md") - before.0).abs() < 1.0);
    let moved = scroll_y(&mut h) - before.1;
    assert!((moved - 50.0 * pitch).abs() < 1.0, "50 rows down: {moved}");
}

#[test]
fn files_added_above_and_removed_in_view_at_once_hold_the_top_of_the_view() {
    use iron_sheets_core::watch::FsEvent;
    let fx = with_400_notes();
    let many = fx.notes().join("many");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).watcher = None;
    reveal(&mut h, &many.join("n300.md"));
    let before = row_y(&h, "n300.md");
    let new: Vec<_> = (0..5).map(|n| many.join(format!("a{n}.md"))).collect();
    let gone: Vec<_> = (305..310).map(|n| many.join(format!("n{n}.md"))).collect();
    new.iter()
        .for_each(|p| std::fs::write(p, "").expect("write"));
    gone.iter()
        .for_each(|p| std::fs::remove_file(p).expect("remove"));
    let events = new.into_iter().map(FsEvent::Changed);
    outside(
        &mut h,
        events
            .chain(gone.into_iter().map(FsEvent::Removed))
            .collect(),
    );
    assert!((row_y(&h, "n300.md") - before).abs() < 1.0);
}
