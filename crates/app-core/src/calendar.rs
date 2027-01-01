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

pub fn week_starts_sunday(cfg: &AppConfig, lang: crate::i18n::Lang) -> bool {
    match cfg.calendar_week_start {
        iron_sheets_core::config::WeekStart::Sunday => true,
        iron_sheets_core::config::WeekStart::Monday => false,
        iron_sheets_core::config::WeekStart::Auto => lang == crate::i18n::Lang::En,
    }
}

pub fn lang(cfg: &AppConfig) -> crate::i18n::Lang {
    crate::i18n::Lang::from_id(&cfg.calendar_language).unwrap_or_else(crate::i18n::current)
}

pub fn month_name(lang: crate::i18n::Lang, m: u32) -> &'static str {
    locale(lang).months[(m.clamp(1, 12) - 1) as usize]
}

pub fn weekday_min(lang: crate::i18n::Lang, from_sunday: usize) -> &'static str {
    locale(lang).weekdays_min[from_sunday % 7]
}

pub fn column(d: Ymd, sunday_first: bool) -> u32 {
    (d.weekday() + u32::from(sunday_first)) % 7
}

const TOKENS: [&str; 33] = [
    "YYYY", "YY", "Y", "Qo", "Q", "MMMM", "MMM", "Mo", "MM", "M", "DDDD", "DDDo", "DDD", "Do",
    "DD", "D", "dddd", "ddd", "do", "dd", "d", "E", "e", "Wo", "WW", "W", "wo", "ww", "w", "GGGG",
    "GG", "gggg", "gg",
];

struct Locale {
    months: [&'static str; 12],
    months_short: [&'static str; 12],
    weekdays: [&'static str; 7],
    weekdays_short: [&'static str; 7],
    weekdays_min: [&'static str; 7],
    dow: u32,
    doy: u32,
    english_ordinals: bool,
}

const EN: Locale = Locale {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    weekdays: [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
    weekdays_short: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    weekdays_min: ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
    dow: 0,
    doy: 6,
    english_ordinals: true,
};

const DE: Locale = Locale {
    months: [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    months_short: [
        "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sep.", "Okt.", "Nov.",
        "Dez.",
    ],
    weekdays: [
        "Sonntag",
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
    ],
    weekdays_short: ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."],
    weekdays_min: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
    dow: 1,
    doy: 4,
    english_ordinals: false,
};

fn locale(lang: crate::i18n::Lang) -> &'static Locale {
    match lang {
        crate::i18n::Lang::En => &EN,
        crate::i18n::Lang::De => &DE,
    }
}

fn nth(n: u32, loc: &Locale) -> String {
    if !loc.english_ordinals {
        return format!("{n}.");
    }
    let s = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{s}")
}

fn render(fmt: &str, d: Ymd, loc: &Locale) -> Option<String> {
    use chrono::Datelike;
    let n = chrono::NaiveDate::from_ymd_opt(d.y, d.m, d.d)?;
    let sun = n.weekday().num_days_from_sunday();
    let local = (sun + 7 - loc.dow) % 7;
    let anchor =
        (n - chrono::Days::new(u64::from(local))) + chrono::Days::new(u64::from(loc.doy - loc.dow));
    let (lw, ly) = ((anchor.ordinal() - 1) / 7 + 1, anchor.year());
    let iso = n.iso_week();
    let (mut out, mut rest, mut has) = (String::new(), fmt, 0u16);
    while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some(end) = rest.find(']')
        {
            out.push_str(&rest[1..end]);
            rest = &rest[end + 1..];
            continue;
        }
        let Some(t) = TOKENS.iter().find(|t| rest.starts_with(**t)) else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        rest = &rest[t.len()..];
        has |= match t.as_bytes()[0] {
            b'Y' => 1,
            b'M' => 2,
            b'D' if t.starts_with("DDD") => 8,
            b'D' => 4,
            b'G' => 16,
            b'W' => 32,
            b'g' => 128,
            b'w' => 256,
            b'Q' => 0,
            _ => 64,
        };
        let v = match *t {
            "YYYY" => format!("{:04}", n.year()),
            "YY" => format!("{:02}", n.year().rem_euclid(100)),
            "Y" => n.year().to_string(),
            "Qo" => nth(n.month0() / 3 + 1, loc),
            "Q" => (n.month0() / 3 + 1).to_string(),
            "MMMM" => loc.months[n.month0() as usize].to_string(),
            "MMM" => loc.months_short[n.month0() as usize].to_string(),
            "Mo" => nth(n.month(), loc),
            "MM" => format!("{:02}", n.month()),
            "M" => n.month().to_string(),
            "DDDD" => format!("{:03}", n.ordinal()),
            "DDDo" => nth(n.ordinal(), loc),
            "DDD" => n.ordinal().to_string(),
            "Do" => nth(n.day(), loc),
            "DD" => format!("{:02}", n.day()),
            "D" => n.day().to_string(),
            "dddd" => loc.weekdays[sun as usize].to_string(),
            "ddd" => loc.weekdays_short[sun as usize].to_string(),
            "dd" => loc.weekdays_min[sun as usize].to_string(),
            "do" => nth(sun, loc),
            "d" => sun.to_string(),
            "e" => local.to_string(),
            "E" => n.weekday().number_from_monday().to_string(),
            "Wo" => nth(iso.week(), loc),
            "WW" => format!("{:02}", iso.week()),
            "W" => iso.week().to_string(),
            "wo" => nth(lw, loc),
            "ww" => format!("{lw:02}"),
            "w" => lw.to_string(),
            "GGGG" => format!("{:04}", iso.year()),
            "GG" => format!("{:02}", iso.year().rem_euclid(100)),
            "gggg" => format!("{ly:04}"),
            _ => format!("{:02}", ly.rem_euclid(100)),
        };
        out.push_str(&v);
    }
    let unique = has & 1 != 0 && (has & 6 == 6 || has & 8 != 0)
        || has & 112 == 112
        || has & (128 | 256 | 64) == 128 | 256 | 64;
    unique.then_some(out)
}

pub fn format_name(fmt: &str, d: Ymd) -> String {
    format_name_in(fmt, d, crate::i18n::current())
}

pub fn format_pins_one_day(fmt: &str) -> bool {
    render(fmt, Ymd::today(), locale(crate::i18n::current())).is_some()
}

pub fn format_name_in(fmt: &str, d: Ymd, lang: crate::i18n::Lang) -> String {
    let loc = locale(lang);
    render(fmt, d, loc)
        .or_else(|| render(DEFAULT_FORMAT, d, loc))
        .unwrap_or_default()
}

fn push_rel(p: &mut PathBuf, setting: &str, v: &str, allow_empty: bool) -> Result<(), String> {
    let v = v.trim();
    if v.is_empty() && allow_empty {
        return Ok(());
    }
    for c in v.split(['/', '\\']) {
        let c = if c == "." || c == ".." {
            c
        } else {
            c.trim_end_matches(['.', ' '])
        };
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

fn daily_dir(cfg: &AppConfig, root: &Path) -> Option<PathBuf> {
    let mut p = root.to_path_buf();
    push_rel(&mut p, "", &cfg.daily_folder, true).ok()?;
    Some(p)
}

fn in_subfolder(dir: &Path, name: &Path, note: &Path) -> bool {
    note.starts_with(dir) && note.ends_with(name)
}

pub fn existing_daily(cfg: &AppConfig, root: &Path, g: &Index, d: Ymd) -> Option<PathBuf> {
    let exact = daily_path(cfg, root, d).ok()?;
    if g.by_path(&exact).is_some() {
        return Some(exact);
    }
    if !cfg.calendar_subfolders {
        return None;
    }
    let dir = daily_dir(cfg, root)?;
    let name = exact.strip_prefix(&dir).ok()?.to_path_buf();
    g.notes()
        .map(|n| &n.path)
        .filter(|p| in_subfolder(&dir, &name, p))
        .min_by_key(|p| (p.components().count(), *p))
        .cloned()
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

pub(crate) fn template_dir(cfg: &AppConfig, root: &Path) -> Result<PathBuf, String> {
    Ok(match template_path(cfg, root)? {
        Some(p) => p.parent().unwrap_or(root).to_path_buf(),
        None => root.join("Templates"),
    })
}

pub(crate) fn read_template(p: &Path) -> Result<String, String> {
    use std::io::Read;
    let failed = |e: std::io::Error| fill(tr("Template: {error}"), &[("error", &e.to_string())]);
    let f = std::fs::File::open(p).map_err(failed)?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(tr("Template: not a file").into());
    }
    let mut text = String::new();
    f.take(TEMPLATE_MAX + 1)
        .read_to_string(&mut text)
        .map_err(failed)?;
    if text.len() as u64 > TEMPLATE_MAX {
        return Err(tr("Template: larger than 1 MiB").into());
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
        let sub = root
            .filter(|_| cfg.calendar_subfolders)
            .and_then(|r| Some((r, daily_dir(cfg, r)?)));
        if let Some((root, dir)) = sub {
            let mut names = rustc_hash::FxHashMap::default();
            for d in 1..=days_in_month(self.month.0, self.month.1) {
                let day = Ymd {
                    y: self.month.0,
                    m: self.month.1,
                    d,
                };
                if let Some(name) = daily_path(cfg, root, day)
                    .ok()
                    .and_then(|p| Some(p.strip_prefix(&dir).ok()?.to_path_buf()))
                    && let Some(file) = name.file_name()
                {
                    names.insert(file.to_os_string(), (name.clone(), d));
                }
            }
            for n in g.notes().filter(|n| n.path.starts_with(&dir)) {
                if let Some((name, d)) = n.path.file_name().and_then(|f| names.get(f))
                    && n.path.ends_with(name)
                {
                    self.marks |= 1 << d;
                }
            }
        } else if let Some(root) = root {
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
    let found = state
        .config
        .calendar_subfolders
        .then(|| existing_daily(state.config, &root, &state.indexer.index().read(), date))
        .flatten();
    let path = found.unwrap_or(path);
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
            let (made, template_error) = if root.is_dir() {
                create(&path, date, template, heading)
            } else {
                (Err(std::io::ErrorKind::NotFound.into()), None)
            };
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

pub(crate) fn filled(template: &str, path: &Path, date: Ymd) -> String {
    let title = path.file_stem().unwrap_or_default().to_string_lossy();
    let day = format!("{:04}-{:02}-{:02}", date.y, date.m, date.d);
    template
        .replace("{{date}}", &day)
        .replace("{{title}}", &title)
}

fn create(
    path: &Path,
    date: Ymd,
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
            Ok(Some(t)) => (filled(&t, path, date), None),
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
        let en = |f: &str, d| format_name_in(f, d, crate::i18n::Lang::En);
        let de = |f: &str, d| format_name_in(f, d, crate::i18n::Lang::De);
        assert_eq!(en("YYYY-MM-DD", d), "2026-03-07");
        assert_eq!(en("DD.MM.YYYY", d), "07.03.2026");
        assert_eq!(en("YYYY/MM/YYYY-MM-DD", d), "2026/03/2026-03-07");
        assert_eq!(
            en("[daily]", d),
            "2026-03-07",
            "a pattern without all tokens falls back"
        );
        assert_eq!(
            en("YYYY-MM-DD dddd ddd dd d E", d),
            "2026-03-07 Saturday Sat Sa 6 6"
        );
        assert_eq!(
            en("[Day] Do MMMM YY, MMM Mo Qo DDD DDDD", d),
            "Day 7th March 26, Mar 3rd 1st 66 066"
        );
        assert_eq!(en("GGGG-[W]WW-E", ymd(2027, 1, 1)), "2026-W53-5");
        assert_eq!(en("gggg-ww-e", ymd(2026, 12, 31)), "2027-01-4");
        assert_eq!(en("gggg [w]w d", ymd(2026, 1, 3)), "2026 w1 6");
        assert_eq!(en("Y M D Do", ymd(2026, 3, 22)), "2026 3 22 22nd");
        assert_eq!(
            de("dddd, Do MMMM YYYY ddd dd MMM", d),
            "Samstag, 7. März 2026 Sa. Sa März"
        );
        assert_eq!(de("dd D. MMM YYYY", ymd(2026, 10, 1)), "Do 1. Okt. 2026");
        assert_eq!(de("gggg-[W]ww-e", ymd(2027, 1, 1)), "2026-W53-4");
        assert_eq!(de("gggg-[W]ww-e", ymd(2026, 3, 9)), "2026-W11-0");
        let d9 = ymd(2026, 3, 9);
        assert_eq!(
            en("GGGG-WW-Q", d9),
            en("YYYY-MM-DD", d9),
            "a quarter is no weekday"
        );
        assert_eq!(
            en("gggg-WW-E", d9),
            en("YYYY-MM-DD", d9),
            "ISO week with locale year"
        );
        assert_eq!(en("gggg-[W]ww-e", ymd(2026, 3, 9)), "2026-W11-1");
        assert_eq!(
            format_name("YYYY-MM", d),
            "2026-03-07",
            "not one day per name"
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
            daily_folder: "Notes. /x".into(),
            daily_format: "YYYY/MM [Jan.]/DD".into(),
            ..Default::default()
        };
        assert_eq!(
            daily_path(&cfg, Path::new("r"), d),
            Ok(Path::new("r")
                .join("Notes")
                .join("x")
                .join("2026")
                .join("03 Jan")
                .join("07.md")),
            "Windows drops trailing dots and spaces, so they never reach a path"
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
        let tpl = "---\ndate: {{date}}\n---\n# {{title}}\n{{time}} {{date\n";
        std::fs::write(st.vault_path("tpl.md"), tpl).unwrap();
        st.config.daily_format = "[Log] DD.MM.YYYY".into();
        open_daily_and_wait(&mut st, day);
        assert_eq!(
            std::fs::read_to_string(st.vault_path("Logs/Daily/Log 24.11.2026.md")).unwrap(),
            "---\ndate: 2026-11-24\n---\n# Log 24.11.2026\n{{time}} {{date\n"
        );
        st.config.daily_format = "DD.MM.YYYY".into();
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
    fn a_missing_workspace_folder_is_reported_not_made_again() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        st.config.module_calendar = true;
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        let root = st.workspace.roots[0].clone();
        std::fs::remove_dir_all(&root).unwrap();
        open_daily_and_wait(&mut st, ymd(2026, 1, 2));
        assert!(!root.exists());
        assert!(st.status.current().is_some_and(|m| m.error));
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

    #[test]
    fn subfolder_daily_notes_are_marked_and_opened_when_asked() {
        let (_d, mut st) = crate::test_support::state_with(&[
            ("Daily/2026-11-03.md", "x"),
            ("Daily/Sub/2026-11-05.md", "x"),
            ("Daily/Sub/Deep/2026-11-07.md", "x"),
            ("Daily/Z/2026-11-05.md", "x"),
            ("Other/2026-11-09.md", "x"),
        ]);
        let root = st.workspace.roots.first().cloned();
        let mut m = CalendarModel::new(ymd(2026, 11, 24));
        st.config.calendar_subfolders = true;
        assert!(m.update(&st.indexer.index(), &st.config, 1, root.as_deref()));
        let marked: Vec<u32> = (1..=30).filter(|d| m.has_note(*d)).collect();
        assert_eq!(marked, [3, 5, 7]);
        st.config.module_calendar = true;
        let cx = &mut crate::modules::ModuleCx {
            waker: &st.waker,
            commands: &mut st.commands,
        };
        st.modules.sync(crate::modules::DEFS, &st.config, cx);
        open_daily_and_wait(&mut st, ymd(2026, 11, 7));
        let p = st.vault_path("Daily/Sub/Deep/2026-11-07.md");
        assert_eq!(st.tabs.active_path(), Some(p.as_path()));
        assert!(!st.vault_path("Daily/2026-11-07.md").exists());
        let g = st.indexer.index();
        let found = existing_daily(
            &st.config,
            &root.clone().expect("root"),
            &g.read(),
            ymd(2026, 11, 5),
        );
        assert_eq!(
            found,
            Some(st.vault_path("Daily/Sub/2026-11-05.md")),
            "same depth: sorted path wins"
        );
        st.config.calendar_subfolders = false;
        assert!(m.update(&st.indexer.index(), &st.config, 2, root.as_deref()));
        assert!((1..=30).all(|d| m.has_note(d) == (d == 3)));
    }

    #[test]
    fn the_week_starts_by_setting_or_app_language() {
        use crate::i18n::Lang;
        use iron_sheets_core::config::WeekStart;
        let cfg = |w| AppConfig {
            calendar_week_start: w,
            ..Default::default()
        };
        assert!(week_starts_sunday(&cfg(WeekStart::Auto), Lang::En));
        assert!(!week_starts_sunday(&cfg(WeekStart::Auto), Lang::De));
        assert!(!week_starts_sunday(&cfg(WeekStart::Monday), Lang::En));
        assert!(week_starts_sunday(&cfg(WeekStart::Sunday), Lang::De));
        let sun = ymd(2026, 11, 1);
        assert_eq!((column(sun, false), column(sun, true)), (6, 0));
        let mon = ymd(2026, 11, 2);
        assert_eq!((column(mon, false), column(mon, true)), (0, 1));
    }

    #[test]
    fn the_calendar_language_follows_the_app_unless_set() {
        use crate::i18n::Lang;
        let mut cfg = AppConfig::default();
        assert_eq!(lang(&cfg), crate::i18n::current());
        cfg.calendar_language = "de".into();
        assert_eq!(lang(&cfg), Lang::De);
        assert_eq!(month_name(lang(&cfg), 3), "März");
        assert_eq!(weekday_min(lang(&cfg), 1), "Mo");
        assert_eq!(weekday_min(lang(&cfg), 3), "Mi");
        assert!(!week_starts_sunday(&cfg, lang(&cfg)));
        cfg.calendar_language = "en".into();
        assert_eq!(
            (month_name(lang(&cfg), 12), weekday_min(lang(&cfg), 0)),
            ("December", "Su")
        );
        assert!(week_starts_sunday(&cfg, lang(&cfg)));
    }
}
