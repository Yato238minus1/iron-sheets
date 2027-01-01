use crate::state::AppState;
use crossbeam_channel::{Receiver, TryRecvError};
use iron_sheets_app_core::child::{self, Limits};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::tabs::Tabs;
use iron_sheets_core::office::Stop;
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};
use std::process::Command as Program;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

const SCRIPT: &str = include_str!("office_exact.ps1");
const MAX_PDF: u64 = 512 << 20;
const EXPORT: Limits = Limits {
    timeout: Duration::from_secs(120),
    output: 1 << 20,
};
const CLOSE: Limits = Limits {
    timeout: Duration::from_secs(20),
    output: 1 << 20,
};

pub type Pdf = Result<Arc<Vec<u8>>, String>;
pub type Export = fn(&Path, &Stop) -> Pdf;

fn office_app(path: &Path) -> &'static str {
    let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
    match ext.to_str() {
        Some("pptx") => "PowerPoint",
        Some("docx" | "odt") => "Word",
        _ => "Excel",
    }
}

fn from_the_internet(path: &Path) -> bool {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::read(stream).is_ok_and(|b| {
        let text = String::from_utf8_lossy(&b);
        text.contains("ZoneId=3") || text.contains("ZoneId=4")
    })
}

const LEFT_OVER: Duration = Duration::from_secs(600);

fn sweep(temp: &Path, now: SystemTime) {
    for e in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let ours = e
            .file_name()
            .to_string_lossy()
            .starts_with("iron-sheets-office-");
        let old = || {
            let made = e.metadata().and_then(|m| m.modified()).ok()?;
            now.duration_since(made).ok()
        };
        if ours && old().is_some_and(|age| age > LEFT_OVER) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> std::io::Result<Folder> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("iron-sheets-office-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir)?;
        Ok(Folder(dir))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn powershell(script: &str) -> Program {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let exe = Path::new(&windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = Program::new(exe);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
    ]);
    cmd.args(["-Command", script]);
    cmd
}

fn close_hidden(pid_file: &Path) {
    let pid = std::fs::read_to_string(pid_file).unwrap_or_default();
    let Ok(pid) = pid.trim().trim_start_matches('\u{feff}').parse::<u32>() else {
        return;
    };
    let script = format!(
        "Get-Process -Id {pid} -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -in 'WINWORD','EXCEL','POWERPNT' -and $_.MainWindowHandle -eq 0 }} | Stop-Process -Force"
    );
    let _ = child::run(&mut powershell(&script), CLOSE, || false, |_| Ok(()));
}

fn run(cmd: &mut Program, pid: &Path, stop: &Stop) -> Result<(), String> {
    let cancelled = || stop.load(Ordering::Relaxed) && pid.exists();
    child::run(cmd, EXPORT, cancelled, |_| Ok(()))
        .map(|_| ())
        .inspect_err(|_| close_hidden(pid))
}

pub fn export(path: &Path, stop: &Stop) -> Pdf {
    static ONE: Mutex<()> = Mutex::new(());
    let app = office_app(path);
    if from_the_internet(path) {
        return Err(tr("This file was downloaded from the internet. If you trust it, allow it in its Windows properties first").into());
    }
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    if stop.load(Ordering::Relaxed) {
        return Err(tr("Cancelled").into());
    }
    let text = |e: std::io::Error| e.to_string();
    sweep(&std::env::temp_dir(), SystemTime::now());
    let dir = Folder::new().map_err(text)?;
    let copy = dir.0.join(path.file_name().unwrap_or_default());
    std::fs::copy(path, &copy).map_err(text)?;
    let (pdf, pid) = (dir.0.join("out").join("pages.pdf"), dir.0.join("out.pid"));
    std::fs::create_dir(dir.0.join("out")).map_err(text)?;
    let mut cmd = powershell(SCRIPT);
    cmd.env("IRON_SHEETS_APP", app)
        .env("IRON_SHEETS_IN", &copy)
        .env("IRON_SHEETS_OUT", &pdf)
        .env("IRON_SHEETS_PID", &pid)
        .env("IRON_SHEETS_OWNER", std::process::id().to_string());
    run(&mut cmd, &pid, stop)?;
    if std::fs::metadata(&pdf).map_err(text)?.len() > MAX_PDF {
        return Err(tr("The file is too large to show here").into());
    }
    Ok(Arc::new(std::fs::read(&pdf).map_err(text)?))
}

struct Job {
    rx: Receiver<Pdf>,
    stop: Stop,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn start(ctx: &egui::Context, path: &Path, export: Export) -> Job {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let stop = Stop::default();
    let (end, failed) = (stop.clone(), tx.clone());
    let (path, ctx) = (path.to_path_buf(), ctx.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-office".into())
        .spawn(move || {
            let _ = tx.send(export(&path, &end));
            crate::platform_egui::wake_root(&ctx);
        });
    if let Err(e) = spawned {
        let _ = failed.send(Err(e.to_string()));
    }
    Job { rx, stop }
}

struct Pages {
    mtime: Option<SystemTime>,
    job: Option<Job>,
    pdf: Option<(u64, Arc<Vec<u8>>)>,
    error: Option<String>,
}

pub struct ExactViews {
    tabs: FxHashSet<u64>,
    files: FxHashMap<PathBuf, Pages>,
    versions: u64,
    #[doc(hidden)]
    pub export: Export,
}

impl Default for ExactViews {
    fn default() -> Self {
        ExactViews {
            tabs: FxHashSet::default(),
            files: FxHashMap::default(),
            versions: 0,
            export,
        }
    }
}

impl ExactViews {
    pub fn in_flight(&self) -> usize {
        self.files.values().filter(|f| f.job.is_some()).count()
    }

    pub fn prune(&mut self, tabs: &Tabs) {
        if self.tabs.is_empty() && self.files.is_empty() {
            return;
        }
        self.tabs.retain(|id| tabs.tabs.iter().any(|t| t.id == *id));
        let on = &self.tabs;
        self.files
            .retain(|p, _| (tabs.tabs.iter()).any(|t| t.path == *p && on.contains(&t.id)));
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) -> bool {
        let Some(tab) = state.tabs.tabs.get(tab_index) else {
            return false;
        };
        let (path, id) = (tab.path.clone(), tab.id);
        let program = office_app(&path);
        let named = |text: &str| fill(text, &[("program", program)]);
        let mut on = self.tabs.contains(&id);
        ui.horizontal(|ui| {
            ui.toggle_value(&mut on, tr("Exact view"))
                .on_hover_text(named(tr(
                    "Shows the pages as {program} prints them; {program} must be installed",
                )));
            if on && ui.button(tr("Open in default app")).clicked() {
                state.commands.push(Command::OpenExternal(path.clone()));
            }
        });
        if !on {
            self.tabs.remove(&id);
            return false;
        }
        self.tabs.insert(id);
        let mtime = state.docs.get(&path).and_then(|d| d.disk_mtime);
        let export = self.export;
        let file = self.files.entry(path.clone()).or_insert_with(|| Pages {
            mtime,
            job: Some(start(ui.ctx(), &path, export)),
            pdf: None,
            error: None,
        });
        if file.mtime != mtime {
            file.mtime = mtime;
            file.job = Some(start(ui.ctx(), &path, export));
        }
        let done = match file.job.as_ref().map(|j| j.rx.try_recv()) {
            Some(Ok(done)) => Some(done),
            Some(Err(TryRecvError::Disconnected)) => Some(Err(tr("the worker stopped").into())),
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        if let Some(done) = done {
            file.job = None;
            file.error = None;
            match done {
                Ok(bytes) => {
                    self.versions += 1;
                    file.pdf = Some((self.versions, bytes));
                }
                Err(e) => file.error = Some(e),
            }
        }
        if file.job.is_some() {
            ui.weak(named(tr("{program} is preparing the pages...")));
        } else if let Some(e) = &file.error {
            let text = fill(
                tr("{program} could not show the file: {error}"),
                &[("program", program), ("error", e)],
            );
            ui.colored_label(ui.visuals().error_fg_color, text);
            if ui.button(tr("Retry")).clicked() {
                file.job = Some(start(ui.ctx(), &path, export));
            }
        }
        if let Some(pdf) = file.pdf.clone() {
            let mut viewer = std::mem::take(&mut state.ui.pdf_preview);
            let mut sync = crate::pdf::SyncIo::default();
            viewer.show_memory(ui, state, tab_index, &path, pdf, &mut sync);
            state.ui.pdf_preview = viewer;
        } else if file.job.is_some() {
            let area = ui.available_rect_before_wrap();
            let pulse = ui.style().animation_time > 0.0
                && state.config.animations_on(state.system_animations);
            let color = crate::skeleton::fill(ui, pulse);
            let (left, width) = (area.left() + 16.0, area.width() * 0.8);
            crate::skeleton::text_rows(ui, area, left, width, 16.0, color);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_downloaded_file_is_not_given_to_office() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.docx");
        std::fs::write(&p, "x").unwrap();
        assert!(!from_the_internet(&p));
        let mark = format!("{}:Zone.Identifier", p.display());
        std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert!(from_the_internet(&p));
        assert!(export(&p, &Stop::default()).is_err());
    }

    #[test]
    fn a_closed_tab_ends_an_export_that_hangs() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("out.pid");
        std::fs::write(&pid, "no number").unwrap();
        let stop = Stop::new(true.into());
        let t0 = std::time::Instant::now();
        assert!(run(&mut powershell("Start-Sleep 60"), &pid, &stop).is_err());
        assert!(t0.elapsed() < Duration::from_secs(50), "{:?}", t0.elapsed());
        std::fs::remove_file(&pid).unwrap();
        assert!(
            run(&mut powershell("exit 0"), &pid, &stop).is_ok(),
            "an Office the user has open is not interrupted"
        );
    }

    #[test]
    fn only_old_folders_of_exports_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let made = ["iron-sheets-office-1-0", "other"].map(|n| dir.path().join(n));
        for d in &made {
            std::fs::create_dir(d).unwrap();
        }
        sweep(dir.path(), SystemTime::now());
        assert!(made[0].exists(), "an export may still run");
        sweep(dir.path(), SystemTime::now() + LEFT_OVER * 2);
        assert!(!made[0].exists() && made[1].exists());
    }

    #[test]
    #[ignore = "starts the installed Word, Excel or PowerPoint: set IRON_SHEETS_OFFICE_FILE"]
    fn the_installed_office_makes_the_pages() {
        let p = std::env::var_os("IRON_SHEETS_OFFICE_FILE").expect("a file");
        let pdf = export(Path::new(&p), &Stop::default()).expect("pages");
        assert!(pdf.starts_with(b"%PDF"));
    }
}
