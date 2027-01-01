#![allow(dead_code)]
#[cfg(feature = "plugins")]
pub mod plugins;
#[path = "../../../app-core/src/run_folder.rs"]
mod run_folder;
use egui_kittest::Harness;
use iron_sheets::{App, AppOptions};
use iron_sheets_core::config::AppConfig;
use iron_sheets_core::paths::AppDirs;
pub use run_folder::*;
use std::path::{Path, PathBuf};

pub struct Fx {
    pub dir: tempfile::TempDir,
}

pub struct Slot {
    pub opts: Option<AppOptions>,
    pub app: Option<App>,
    pub host: Option<iron_sheets::app::HostCell>,
}

impl Slot {
    pub fn app(&mut self) -> &mut App {
        self.app.as_mut().expect("app created on first frame")
    }
}

pub fn host_windows(h: &mut Harness<'static, Slot>) {
    h.ctx.set_embed_viewports(false);
    let slot = h.state_mut();
    slot.host = Some(iron_sheets::app::host(slot.app()));
}

pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(720.0, 520.0);

pub fn window_input(vid: egui::ViewportId, time: f64, events: Vec<egui::Event>) -> egui::RawInput {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, WINDOW_SIZE);
    let info = egui::ViewportInfo {
        inner_rect: Some(rect),
        outer_rect: Some(rect),
        focused: Some(true),
        native_pixels_per_point: Some(1.0),
        ..Default::default()
    };
    egui::RawInput {
        viewport_id: vid,
        viewports: std::iter::once((vid, info)).collect(),
        screen_rect: Some(rect),
        events,
        time: Some(time),
        focused: true,
        ..Default::default()
    }
}

pub fn run_deferred(
    h: &mut Harness<'static, Slot>,
    cb: &std::sync::Arc<egui::DeferredViewportUiCallback>,
    input: egui::RawInput,
) -> egui::FullOutput {
    let ctx = h.ctx.clone();
    let slot = h.state_mut();
    let cell = slot.host.clone();
    if let Some(c) = &cell {
        *c.lock() = slot.app.take();
    }
    let mut out = ctx.run_ui(input, |ui| cb(ui));
    out.textures_delta.clear();
    if let Some(c) = &cell {
        h.state_mut().app = c.lock().take();
    }
    out
}

const NOTES: &[(&str, &str)] = &[
    (
        "Welcome.md",
        "# Welcome\n\nStart with [[Projects/Plan]] and [[Ideas]].\n\n- [ ] task one\n- [x] task two\n",
    ),
    (
        "Ideas.md",
        "# Ideas\n\nSee [[Welcome]] and [[Reading#Books]].\n\n> a quote\n",
    ),
    (
        "Reading.md",
        "# Reading\n\n## Books\n\nA list with a [link](https://example.org).\n\n## Papers\n\nNone yet.\n",
    ),
    (
        "Projects/Plan.md",
        "# Plan\n\nBack to [[Welcome]].\n\n| a | b |\n|---|---|\n| 1 | 2 |\n",
    ),
    (
        "Projects/Tasks.md",
        "# Tasks\n\n1. first\n2. second\n\nSee [[Plan]].\n",
    ),
    (
        "Projects/Archive/Old.md",
        "# Old\n\nOld stuff, see [[Plan]].\n",
    ),
    ("Projects/Archive/Older.md", "# Older\n\nEven older.\n"),
    (
        "Math.md",
        "# Math\n\nInline $a^2 + b^2 = c^2$ and\n\n$$\\int_0^1 x dx$$\n",
    ),
];

const JOURNAL: &[(&str, &str)] = &[
    ("2024-01-01.md", "# New year\n\nResolutions: [[Ideas]].\n"),
    ("2024-01-02.md", "# Day two\n\nWorked on [[Plan]].\n"),
    ("2024-01-03.md", "# Day three\n\nRead [[Reading]].\n"),
    ("Report.typ", "= Report\n\nSome *Typst* text with $x^2$.\n"),
];

pub fn make_vault(base: &Path) -> (PathBuf, PathBuf) {
    let (notes, journal) = (base.join("notes"), base.join("journal"));
    for (root, files) in [(&notes, NOTES), (&journal, JOURNAL)] {
        for (rel, text) in files {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            std::fs::write(p, text).expect("write note");
        }
    }
    let mut img = image::RgbaImage::new(64, 48);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgba([(x * 4) as u8, (y * 5) as u8, 160, 255]);
    }
    img.save(journal.join("picture.png")).expect("png");
    (notes, journal)
}

pub fn remove_finished_runs(temp: &Path) {
    let old = std::time::Duration::from_secs(60);
    for e in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let settled = e.metadata().is_ok_and(|m| {
            m.is_dir() && (m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > old))
        });
        if !name.starts_with(RUN_PREFIX) || !settled {
            continue;
        }
        let Ok(lock) = std::fs::File::open(e.path().join("lock")) else {
            continue;
        };
        if lock.try_lock().is_ok() {
            let _ = std::fs::remove_dir_all(e.path());
        }
        drop(lock);
    }
}

impl Fx {
    pub fn new() -> Fx {
        keep_gpu_driver_loaded();
        let dir = tempfile::tempdir().expect("tempdir");
        make_vault(dir.path());
        Fx { dir }
    }
    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }
    pub fn notes(&self) -> PathBuf {
        self.dir.path().join("notes")
    }
    pub fn journal(&self) -> PathBuf {
        self.dir.path().join("journal")
    }
    pub fn dirs(&self) -> AppDirs {
        AppDirs::at(&self.home())
    }
    pub fn opts(&self, paths: Vec<PathBuf>) -> AppOptions {
        let mut o = AppOptions::new(self.dirs());
        o.config = AppConfig {
            autosave_delay_ms: 50,
            ..AppConfig::default()
        };
        if std::env::var_os("IRON_MODULES_OFF").is_some() {
            (
                o.config.module_kanban,
                o.config.module_codehl,
                o.config.module_ligatures,
                o.config.module_git,
                o.config.module_calendar,
            ) = (false, false, false, false, false);
        }
        o.paths = paths;
        o.workspace = Some("test".into());
        o
    }
}

pub fn keep_gpu_driver_loaded() {
    one_temp_dir_for_this_run();
    static INSTANCE: std::sync::LazyLock<egui_wgpu::wgpu::Instance> =
        std::sync::LazyLock::new(|| {
            if let Some(temp) = tempfile::env::temp_dir().parent() {
                remove_finished_runs(temp);
            }
            pollster::block_on(egui_kittest::wgpu::default_wgpu_setup().new_instance())
        });
    std::sync::LazyLock::force(&INSTANCE);
}

pub fn harness(opts: AppOptions) -> Harness<'static, Slot> {
    harness_dt(opts, 0.25)
}

pub fn harness_dt(opts: AppOptions, step_dt: f32) -> Harness<'static, Slot> {
    keep_gpu_driver_loaded();
    iron_sheets::theme::set_row_recording(true);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 720.0))
        .with_step_dt(step_dt)
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, slot: &mut Slot| {
                if slot.app.is_none() {
                    if let Some(o) = slot.opts.take() {
                        let mut app = App::new(ui.ctx(), o);
                        app.state.ui.editor.clip_html = Some(|| None);
                        slot.app = Some(app);
                    }
                }
                if let Some(a) = slot.app.as_mut() {
                    a.frame(ui);
                }
            },
            Slot {
                opts: Some(opts),
                app: None,
                host: None,
            },
        );
    settle(&mut h);
    h
}

pub fn leave_clicks_queued(h: &mut Harness<'static, Slot>) {
    h.ctx
        .options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
}

pub fn settle(h: &mut Harness<'static, Slot>) {
    let start = std::time::Instant::now();
    let mut settled = 0usize;
    while settled < 6 {
        h.step();
        let pending = h.state().app.as_ref().is_some_and(|a| {
            a.state.tree.has_pending_loads()
                || a.state.ui.trees.has_pending_loads()
                || a.state.is_active_tab_loading()
                || a.state.indexer.status().scanning
                || a.state.docs.checks_pending() > 0
                || a.state.docs.reloading() > 0
                || a.state.pending_link.is_some()
                || a.state.dialogs.is_folder_browser_loading()
                || a.state.has_pending_trash()
                || a.state.has_pending_copies()
        }) || iron_sheets_app_core::editor::find_model::busy()
            || iron_sheets::editor::paste_pending(&h.ctx);
        if pending && start.elapsed() < std::time::Duration::from_secs(10) {
            settled = 0;
            std::thread::sleep(std::time::Duration::from_millis(2));
        } else {
            settled += 1;
        }
    }
    h.check_accessibility();
}

pub static GPU_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn shot(h: &mut Harness<'static, Slot>, name: &str) -> PathBuf {
    let dir = std::env::var_os("IRON_SHEETS_SHOTS_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-shots"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).expect("shots dir");
    let img = {
        let _g = GPU_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        h.render().expect("render")
    };
    let p = dir.join(format!("{name}.png"));
    img.save(&p).expect("save png");
    p
}

pub fn wants_immediate_repaint<S>(h: &Harness<'_, S>) -> bool {
    h.output()
        .viewport_output
        .values()
        .any(|v| v.repaint_delay == std::time::Duration::ZERO)
}

pub fn background_work(h: &mut Harness<'static, Slot>) -> Vec<(&'static str, usize)> {
    let st = &mut h.state_mut().app().state;
    iron_sheets::perf::collect_inflight(st);
    let tree = usize::from(st.tree.has_pending_loads());
    let mut busy: Vec<_> = st
        .perf
        .inflight
        .iter()
        .copied()
        .filter(|(_, n)| *n > 0)
        .collect();
    let checks = st.docs.checks_pending();
    let copies = usize::from(st.has_pending_copies());
    let other = [
        ("tree loads", tree),
        ("disk checks", checks),
        ("file jobs", copies),
    ];
    busy.extend(other.into_iter().filter(|(_, n)| *n > 0));
    busy
}

pub fn wait_frames() -> impl Iterator<Item = usize> {
    let start = std::time::Instant::now();
    (0..).take_while(move |_| start.elapsed() < std::time::Duration::from_secs(120))
}

pub fn wait_until(
    h: &mut Harness<'static, Slot>,
    what: &str,
    mut done: impl FnMut(&mut Harness<'static, Slot>) -> bool,
) {
    for _ in wait_frames() {
        h.step();
        if done(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timeout waiting for {what}");
}

pub fn wait_background_idle(h: &mut Harness<'static, Slot>) {
    wait_quiet_frames(h, 3);
}

pub fn wait_quiet_frames(h: &mut Harness<'static, Slot>, frames: usize) {
    let begun = std::time::Instant::now();
    let mut progress = begun;
    let (mut quiet, mut last) = (0, 0);
    while quiet < frames {
        h.step();
        let busy = background_work(h);
        let left = h.state_mut().app().state.ui.md_preview.unlaid;
        if left < last {
            progress = std::time::Instant::now();
        }
        last = left;
        assert!(
            progress.elapsed().as_secs() < 120 && begun.elapsed().as_secs() < 600,
            "background work did not finish: {busy:?}, immediate repaint: {}, asked by {:?}, blocks not laid out: {}",
            wants_immediate_repaint(h),
            h.ctx.repaint_causes(),
            left
        );
        if busy.is_empty() && !wants_immediate_repaint(h) {
            quiet += 1;
        } else {
            quiet = 0;
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

pub fn split_off(state: &mut iron_sheets::state::AppState, tab: u64) {
    use iron_sheets_app_core::layout::{Area, Place, Side};
    let layout = &mut state.ui.dock.layout;
    let shown = layout.focused_tab();
    let place = Place::Edge {
        area: Area::Main,
        side: Side::Right,
    };
    layout.move_tabs(&[tab], place, 0.5);
    if let Some(t) = shown {
        layout.show(t);
    }
}

pub fn area_of(
    h: &mut Harness<'static, Slot>,
    tab: u64,
) -> Option<iron_sheets_app_core::layout::Area> {
    h.state_mut().app().state.ui.dock.layout.area_of(tab)
}

pub fn in_window(h: &mut Harness<'static, Slot>, tab: u64) -> bool {
    area_of(h, tab).is_some_and(iron_sheets_app_core::layout::Area::is_window)
}

pub fn in_sidebar(h: &mut Harness<'static, Slot>, tab: u64) -> bool {
    area_of(h, tab) == Some(iron_sheets_app_core::layout::Area::Left)
}
