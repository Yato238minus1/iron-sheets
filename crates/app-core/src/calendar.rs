use crate::command::Command;
use crate::i18n::{fill, tr};
use crate::state::{AppState, CoreMut};
use iron_sheets_core::config::AppConfig;
use iron_sheets_core::index::Index;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ymd {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Ymd {
    pub fn today() -> Ymd {
        use chrono::Datelike;
        let n = chrono::Local::now().date_naive();
        Ymd {
            y: n.year(),
            m: n.month(),
            d: n.day(),
        }
    }

    pub fn secs_to_midnight() -> u64 {
        use chrono::Timelike;
        86_401 - u64::from(chrono::Local::now().num_seconds_from_midnight()).min(86_400)
    }

    fn days(self) -> i64 {
        let y = i64::from(if self.m <= 2 { self.y - 1 } else { self.y });
        let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
        let doy = (153 * ((i64::from(self.m) + 9) % 12) + 2) / 5 + i64::from(self.d) - 1;
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }

    fn from_days(z: i64) -> Ymd {
        let z = z + 719_468;
        let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        Ymd {
            y: (yoe + era * 400) as i32 + i32::from(m <= 2),
            m,
            d,
        }
    }

    pub fn add_days(self, n: i64) -> Ymd {
        Ymd::from_days(self.days() + n)
    }

    pub fn add_months(self, n: i32) -> Ymd {
        let t = self.y * 12 + self.m as i32 - 1 + n;
        let (y, m) = (t.div_euclid(12), t.rem_euclid(12) as u32 + 1);
        Ymd {
            y,
            m,
            d: self.d.min(days_in_month(y, m)),
        }
    }

    pub fn weekday(self) -> u32 {
        (self.days() + 3).rem_euclid(7) as u32
    }
}

pub const DEFAULT_FORMAT: &str = "YYYY-MM-DD";

pub fn format_name(fmt: &str, d: Ymd) -> String {
    let fmt = if ["YYYY", "MM", "DD"].iter().all(|t| fmt.contains(t)) {
        fmt
    } else {
        DEFAULT_FORMAT
    };
    fmt.replace("YYYY", &format!("{:04}", d.y))
        .replace("MM", &format!("{:02}", d.m))
        .replace("DD", &format!("{:02}", d.d))
}

fn push_rel(p: &mut PathBuf, setting: &str, v: &str, allow_empty: bool) -> Result<(), String> {
    let v = v.trim();
    if v.is_empty() && allow_empty {
        return Ok(());
    }
    for c in v.split(['/', '\\']) {
        if c.is_empty() || c == "." || c == ".." || c.contains(':') {
            return Err(fill(
                tr(
                    "{setting}: \"{value}\" must be a relative path inside the first workspace folder",
                ),
                &[("setting", setting), ("value", v)],
            ));
        }
        p.push(c);
    }
    Ok(())
}

pub fn daily_root<'a>(cfg: &AppConfig, roots: &'a [PathBuf]) -> (Option<&'a PathBuf>, bool) {
    let want = cfg.daily_root.trim();
    match roots
        .iter()
        .find(|r| !want.is_empty() && r.as_path() == Path::new(want))
    {
        Some(r) => (Some(r), false),
        None => (roots.first(), !want.is_empty()),
    }
}

pub fn daily_path(cfg: &AppConfig, root: &Path, d: Ymd) -> Result<PathBuf, String> {
    let mut p = root.to_path_buf();
    push_rel(&mut p, tr("Daily notes folder"), &cfg.daily_folder, true)?;
    let name = format_name(&cfg.daily_format, d);
    let mut file = PathBuf::new();
    push_rel(&mut file, tr("Daily note name"), &name, false)?;
    let mut file = file.into_os_string();
    file.push(".md");
    p.push(file);
    Ok(p)
}

const TEMPLATE_MAX: u64 = 1 << 20;

fn template_path(cfg: &AppConfig, root: &Path) -> Result<Option<PathBuf>, String> {
    if cfg.daily_template.trim().is_empty() {
        return Ok(None);
    }
    let mut p = root.to_path_buf();
    push_rel(
        &mut p,
        tr("Daily note template"),
        &cfg.daily_template,
        false,
    )?;
    Ok(Some(p))
}

fn read_template(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let failed = |e: std::io::Error| {
        fill(
            tr("Daily note template: {error}"),
            &[("error", &e.to_string())],
        )
    };
    let f = std::fs::File::open(p).map_err(failed)?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(tr("Daily note template: not a file").into());
    }
    let mut text = String::new();
    f.take(TEMPLATE_MAX + 1)
        .read_to_string(&mut text)
        .map_err(failed)?;
    if text.len() as u64 > TEMPLATE_MAX {
        return Err(tr("Daily note template: larger than 1 MiB").into());
    }
    Ok(text)
}

pub struct CalendarModel {
    pub month: (i32, u32),
    pub sel: Ymd,
    marks: u32,
    key: Option<((i32, u32), u64, u64)>,
}

impl Default for CalendarModel {
    fn default() -> Self {
        CalendarModel::new(Ymd::today())
    }
}

impl CalendarModel {
    pub fn new(today: Ymd) -> Self {
        CalendarModel {
            month: (today.y, today.m),
            sel: today,
            marks: 0,
            key: None,
        }
    }

    pub fn has_note(&self, day: u32) -> bool {
        self.marks & (1 << day) != 0
    }

    pub fn select(&mut self, d: Ymd) {
        self.sel = d;
        self.month = (d.y, d.m);
    }

    pub fn move_days(&mut self, n: i64) {
        self.select(self.sel.add_days(n));
    }

    pub fn move_months(&mut self, n: i32) {
        self.select(self.sel.add_months(n));
    }

    pub fn update(
        &mut self,
        idx: &parking_lot::RwLock<Index>,
        cfg: &AppConfig,
        config_gen: u64,
        root: Option<&Path>,
    ) -> bool {
        let Some(g) = idx.try_read() else {
            return false;
        };
        let key = Some((self.month, g.generation(), config_gen));
        if self.key == key {
            return true;
        }
        self.marks = 0;
        if let Some(root) = root {
            for d in 1..=days_in_month(self.month.0, self.month.1) {
                let path = daily_path(
                    cfg,
                    root,
                    Ymd {
                        y: self.month.0,
                        m: self.month.1,
                        d,
                    },
                );
                if path.is_ok_and(|p| g.by_path(&p).is_some()) {
                    self.marks |= 1 << d;
                }
            }
        }
        self.key = key;
        true
    }
}

pub(crate) fn open_daily(state: &mut CoreMut<'_>, date: Option<Ymd>) {
    if !state.modules.enabled(crate::modules::CALENDAR) {
        state
            .status
            .error(tr("Calendar is off (Settings, Modules)"));
        return;
    }
    let (root, missing) = daily_root(state.config, &state.workspace.roots);
    let Some(root) = root.cloned() else {
        state
            .status
            .error(tr("Add a folder to the workspace first"));
        return;
    };
    if missing {
        state.status.info(tr(
            "Daily notes folder is not in the workspace: using the first folder",
        ));
    }
    let date = date.unwrap_or_else(Ymd::today);
    let path = match daily_path(state.config, &root, date) {
        Ok(p) => p,
        Err(e) => {
            state.status.error(e);
            return;
        }
    };
    if !state.daily.1.insert(path.clone()) {
        return;
    }
    let heading = format!("# {}\n", format_name(&state.config.daily_format, date));
    let template = template_path(state.config, &root);
    let key = path.clone();
    let (jobs, waker, shown) = (
        state.daily.0.clone(),
        state.waker.clone(),
        path.display().to_string(),
    );
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-daily".into())
        .spawn(move || {
            let (made, template_error) = create(&path, template, heading);
            jobs.lock().push(Created {
                path,
                root,
                made,
                template_error,
            });
            waker.wake();
        });
    if let Err(e) = spawned {
        state.daily.1.remove(&key);
        state.status.error(cannot_create(&shown, &e.to_string()));
    }
}

fn cannot_create(path: &str, error: &str) -> String {
    fill(
        tr("Cannot create {path}: {error}"),
        &[("path", path), ("error", error)],
    )
}

struct Created {
    path: PathBuf,
    root: PathBuf,
    made: std::io::Result<bool>,
    template_error: Option<String>,
}

#[derive(Default)]
pub struct DailyJobs(
    Arc<parking_lot::Mutex<Vec<Created>>>,
    std::collections::HashSet<PathBuf>,
);

fn create(
    path: &Path,
    template: Result<Option<PathBuf>, String>,
    heading: String,
) -> (std::io::Result<bool>, Option<String>) {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => return (Err(std::io::ErrorKind::IsADirectory.into()), None),
        Ok(_) => return (Ok(false), None),
        Err(_) => {}
    }
    let (text, template_error) =
        match template.and_then(|t| t.map(|t| read_template(&t)).transpose()) {
            Ok(Some(t)) => (t, None),
            Ok(None) => (heading, None),
            Err(e) => (heading, Some(e)),
        };
    let made = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut f) => f.write_all(text.as_bytes()).map(|()| true),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
                Err(e) => Err(e),
            }
        });
    (made, template_error)
}

pub fn poll<U>(state: &mut AppState<U>) {
    poll_inner(&mut state.core_mut());
}

fn poll_inner(state: &mut CoreMut<'_>) {
    let done = std::mem::take(&mut *state.daily.0.lock());
    for c in done {
        state.daily.1.remove(&c.path);
        if let Some(e) = c.template_error {
            state.status.error(e);
        }
        match c.made {
            Err(e) => {
                state
                    .status
                    .error(cannot_create(&c.path.display().to_string(), &e.to_string()));
                continue;
            }
            Ok(true) => {
                state.tree.invalidate(&c.root);
                if let Some(dir) = c.path.parent() {
                    state.tree.invalidate(dir);
                }
                state.indexer.file_changed(c.path.clone());
                state.modules.on_save(&c.path);
            }
            Ok(false) => {}
        }
        state.commands.push(Command::OpenPath {
            path: c.path,
            new_tab: false,
            line: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Command, execute};

    fn ymd(y: i32, m: u32, d: u32) -> Ymd {
        Ymd { y, m, d }
    }

    #[test]
    fn leap_years_and_month_lengths() {
        assert!(is_leap(2024) && is_leap(2000) && !is_leap(1900) && !is_leap(2023));
        assert_eq!(
            (
                days_in_month(2024, 2),
                days_in_month(2023, 2),
                days_in_month(2023, 4),
                days_in_month(2023, 12)
            ),
            (29, 28, 30, 31)
        );
    }

    #[test]
    fn weekdays_and_day_arithmetic() {
        assert_eq!(ymd(1970, 1, 1).weekday(), 3);
        assert_eq!(ymd(2024, 2, 29).weekday(), 3);
        assert_eq!(ymd(2026, 11, 1).weekday(), 6);
        assert_eq!(ymd(2000, 3, 1).add_days(-1), ymd(2000, 2, 29));
        assert_eq!(ymd(2023, 12, 31).add_days(1), ymd(2024, 1, 1));
        assert_eq!(ymd(1969, 12, 31).add_days(1), ymd(1970, 1, 1));
        assert_eq!(
            ymd(2026, 11, 24).add_days(400).add_days(-400),
            ymd(2026, 11, 24)
        );
        assert_eq!(ymd(2024, 1, 31).add_months(1), ymd(2024, 2, 29));
        assert_eq!(ymd(2024, 1, 15).add_months(-1), ymd(2023, 12, 15));
        assert_eq!(ymd(2024, 12, 15).add_months(1), ymd(2025, 1, 15));
    }

    #[test]
    fn names_and_paths() {
        let d = ymd(2026, 3, 7);
        assert_eq!(format_name("YYYY-MM-DD", d), "2026-03-07");
        assert_eq!(format_name("DD.MM.YYYY", d), "07.03.2026");
        assert_eq!(format_name("YYYY/MM/YYYY-MM-DD", d), "2026/03/2026-03-07");
        assert_eq!(
            format_name("daily", d),
            "2026-03-07",
            "a pattern without all tokens falls back"
        );
        let cfg = AppConfig {
            daily_folder: "Journal\\Sub/x".into(),
            ..Default::default()
        };
        assert_eq!(
            daily_path(&cfg, Path::new("r"), d),
            Ok(Path::new("r")
                .join("Journal")
                .join("Sub")
                .join("x")
                .join("2026-03-07.md"))
        );
        let cfg = AppConfig {
            daily_folder: String::new(),
            ..Default::default()
        };
        assert_eq!(
            daily_path(&cfg, Path::new("r"), d),
            Ok(Path::new("r").join("2026-03-07.md"))
        );
        for bad in ["../x", "a/../b", "/abs", "a//b", "a/", "C:\\x", "C:x", "."] {
            let cfg = AppConfig {
                daily_folder: bad.into(),
                ..Default::default()
            };
            assert!(
                daily_path(&cfg, Path::new("r"), d)
                    .is_err_and(|e| e.contains("Daily notes folder")),
                "{bad}"
            );
        }
        for bad in ["YYYY-MM-DD/", "../YYYY-MM-DD", "/YYYY-MM-DD", "YYYY//MM-DD"] {
            let cfg = AppConfig {
                daily_format: bad.into(),
                ..Default::default()
            };
            assert!(
                daily_path(&cfg, Path::new("r"), d).is_err_and(|e| e.contains("Daily note name")),
                "{bad}"
            );
        }
    }

    struct P;
    impl crate::platform::Platform for P {
        fn waker(&self) -> std::sync::Arc<dyn crate::platform::Waker> {
            std::sync::Arc::new(crate::test_support::NoopWaker)
        }
        fn clipboard_set(&mut self, _: &str) {}
        fn close_window(&mut self) {}
        fn set_title(&mut self, _: &str) {}
    }

    fn open_daily_and_wait(st: &mut crate::state::AppState<()>, day: Ymd) {
        let _ = execute(st, &mut P, Command::OpenDaily(Some(day)));
        wait_daily(st);
    }

    fn wait_daily(st: &mut crate::state::AppState<()>) {
        let t0 = std::time::Instant::now();
        while Arc::strong_count(&st.daily.0) > 1 && t0.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        poll(st);
        for c in std::mem::take(&mut st.commands) {
            let _ = execute(st, &mut P, c);
        }
    }

    #[test]
    fn creating_a_daily_note_uses_folder_format_and_template() {
        let (_d, mut st) = crate::test_support::state_with(&[("tpl.md", "## Plan\n")]);
        st.config.daily_folder = "Logs/Daily".into();
        st.config.daily_format = "DD.MM.YYYY".into();
        st.config.daily_template = "tpl.md".into();
        st.config.module_calendar = true;
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        let day = ymd(2026, 11, 24);
        let _ = execute(&mut st, &mut P, Command::OpenDaily(Some(day)));
        let p = st.vault_path("Logs/Daily/24.11.2026.md");
        assert!(!st.tabs.is_open(&p), "created on a worker");
        wait_daily(&mut st);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "## Plan\n");
        assert_eq!(st.tabs.active_path(), Some(p.as_path()));
        std::fs::write(&p, "mine").unwrap();
        open_daily_and_wait(&mut st, day);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine");
        st.config.daily_template.clear();
        open_daily_and_wait(&mut st, ymd(2026, 11, 25));
        assert_eq!(
            std::fs::read_to_string(st.vault_path("Logs/Daily/25.11.2026.md")).unwrap(),
            "# 25.11.2026\n"
        );
    }

    #[test]
    fn daily_root_picks_the_chosen_folder_or_falls_back() {
        let roots = [PathBuf::from("a"), PathBuf::from("b")];
        let cfg = |r: &str| AppConfig {
            daily_root: r.into(),
            ..Default::default()
        };
        assert_eq!(daily_root(&cfg(""), &roots), (Some(&roots[0]), false));
        assert_eq!(daily_root(&cfg("b"), &roots), (Some(&roots[1]), false));
        assert_eq!(daily_root(&cfg("gone"), &roots), (Some(&roots[0]), true));
        assert_eq!(daily_root(&cfg("b"), &[]), (None, true));
    }

    #[test]
    fn a_second_root_gets_the_daily_note() {
        let (d, mut st) = crate::test_support::state_with(&[("x.md", "x")]);
        let other = d.path().join("other");
        std::fs::create_dir(&other).unwrap();
        st.workspace.roots.push(other.clone());
        st.config.daily_root = other.to_string_lossy().into_owned();
        st.config.module_calendar = true;
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        open_daily_and_wait(&mut st, ymd(2026, 11, 24));
        assert!(other.join("Daily").join("2026-11-24.md").exists());
    }

    #[test]
    fn bad_settings_create_nothing_and_report() {
        let (_d, mut st) = crate::test_support::state_with(&[("tpl.md", "x")]);
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        for (folder, fmt, tpl) in [
            ("../out", "YYYY-MM-DD", ""),
            ("Daily", "YYYY-MM-DD/", ""),
            ("Daily", "YYYY-MM-DD", "../tpl.md"),
        ] {
            st.config.daily_folder = folder.into();
            st.config.daily_format = fmt.into();
            st.config.daily_template = tpl.into();
            st.status = Default::default();
            open_daily_and_wait(&mut st, ymd(2026, 1, 2));
            assert!(st.status.current().is_some_and(|m| m.error));
        }
        assert!(
            !st.vault_path("../out").exists() && !st.vault_path("Daily/2026-01-02/.md").exists()
        );
    }

    #[test]
    fn a_failed_creation_is_reported_and_opens_nothing() {
        let (_d, mut st) = crate::test_support::state_with(&[("Daily", "a file, not a folder")]);
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        open_daily_and_wait(&mut st, ymd(2026, 1, 2));
        assert!(
            st.status
                .current()
                .is_some_and(|m| m.error && m.text.starts_with("Cannot create"))
        );
        assert!(!st.tabs.is_open(&st.vault_path("Daily/2026-01-02.md")));
    }

    #[test]
    fn a_folder_with_the_daily_note_name_is_reported_not_opened() {
        let (_d, mut st) = crate::test_support::state_with(&[("Daily/2026-01-02.md/x.md", "x")]);
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        open_daily_and_wait(&mut st, ymd(2026, 1, 2));
        assert!(
            st.status
                .current()
                .is_some_and(|m| m.error && m.text.starts_with("Cannot create"))
        );
        assert!(!st.tabs.is_open(&st.vault_path("Daily/2026-01-02.md")));
    }

    #[test]
    fn template_must_be_a_small_file() {
        let (_d, st) = crate::test_support::state_with(&[("big.md", "x")]);
        let root = st.workspace.roots[0].clone();
        std::fs::write(root.join("big.md"), vec![b'a'; (TEMPLATE_MAX + 1) as usize]).unwrap();
        std::fs::create_dir(root.join("dir")).unwrap();
        assert!(read_template(&root.join("big.md")).is_err_and(|e| e.contains("1 MiB")));
        assert!(read_template(&root.join("dir")).is_err());
        assert!(read_template(&root.join("nope.md")).is_err());
    }

    #[test]
    fn marks_follow_the_index() {
        let (_d, st) = crate::test_support::state_with(&[
            ("Daily/2026-11-03.md", "x"),
            ("Daily/2026-12-03.md", "x"),
            ("Daily/Sub/2026-11-05.md", "x"),
        ]);
        let mut m = CalendarModel::new(ymd(2026, 11, 24));
        let root = st.workspace.roots.first().cloned();
        assert!(m.update(
            &st.indexer.index(),
            &st.config,
            st.config_gen,
            root.as_deref()
        ));
        assert!((1..=30).all(|d| m.has_note(d) == (d == 3)));
        m.move_months(1);
        assert!(m.update(
            &st.indexer.index(),
            &st.config,
            st.config_gen,
            root.as_deref()
        ));
        assert!(m.has_note(3) && !m.has_note(4));
        let cfg = AppConfig {
            daily_folder: "Daily\\Sub".into(),
            ..Default::default()
        };
        m.move_months(-1);
        assert!(m.update(
            &st.indexer.index(),
            &cfg,
            st.config_gen + 1,
            root.as_deref()
        ));
        assert!((1..=30).all(|d| m.has_note(d) == (d == 5)));
    }
}
