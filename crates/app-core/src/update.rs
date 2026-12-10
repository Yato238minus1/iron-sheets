use crate::command::Command;
use crate::i18n::{fill, tr};
use crate::state::AppState;
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::config::UpdateMode;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use crate::REPO;
pub const NO_RELEASE: &str = crate::tr_noop!("no release is published yet");
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const SUMS: &str = "SHA256SUMS";
#[cfg(all(any(windows, target_os = "linux"), target_arch = "x86_64"))]
const FULL: bool = cfg!(all(
    feature = "kanban",
    feature = "git",
    feature = "quotes",
    feature = "webview",
    feature = "collab",
    feature = "plugins",
));
#[cfg(all(windows, target_arch = "x86_64"))]
pub const ASSET: Option<&str> = Some(if FULL {
    "iron-sheets-full-x86_64-pc-windows-msvc.exe"
} else {
    "iron-sheets-x86_64-pc-windows-msvc.exe"
});
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const ASSET: Option<&str> = Some(if FULL {
    "iron-sheets-full-x86_64-unknown-linux-gnu"
} else {
    "iron-sheets-x86_64-unknown-linux-gnu"
});
#[cfg(not(all(any(windows, target_os = "linux"), target_arch = "x86_64")))]
pub const ASSET: Option<&str> = None;
const DAY: u64 = 24 * 60 * 60;
const MAX_BYTES: u64 = 256 << 20;

pub type Progress<'a> = &'a mut dyn FnMut(u64, Option<u64>);
pub type FetchFn = dyn Fn(&str, Progress) -> Result<Vec<u8>, String> + Send + Sync;
pub type Fetch = Arc<FetchFn>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Check,
    Install,
    Notes,
    Later,
    Restart,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub asset: Option<String>,
    pub sums: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Checking,
    Available,
    Downloading(u8),
    Ready(PathBuf),
    Failed(String),
}

enum Msg {
    Checked(Result<(Release, bool), String>),
    Progress(u8),
    Installed(Result<PathBuf, String>),
}

pub struct Updater {
    pub phase: Phase,
    pub release: Option<Release>,
    pub installable: bool,
    pub visible: bool,
    pub startup: bool,
    manual: bool,
    restarting: bool,
    fetch: Option<Fetch>,
    exe: Option<PathBuf>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for Updater {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Updater {
            phase: Phase::Idle,
            release: None,
            installable: false,
            visible: false,
            startup: false,
            manual: false,
            restarting: false,
            fetch: None,
            exe: None,
            tx,
            rx,
        }
    }
}

impl Updater {
    pub fn set_fetch(&mut self, fetch: Fetch) {
        self.fetch = Some(fetch);
    }

    pub fn set_exe(&mut self, exe: PathBuf) {
        self.exe = Some(exe);
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Checking | Phase::Downloading(_))
    }
}

static RESTART: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn restart_if_requested() {
    let exe = RESTART.lock().ok().and_then(|mut g| g.take());
    if let Some(exe) = exe {
        if let Err(e) = std::process::Command::new(&exe).spawn() {
            eprintln!("iron-sheets: cannot start {}: {e}", exe.display());
        }
    }
}

pub fn execute<U>(st: &mut AppState<U>, cmd: Command) -> Option<Command> {
    let Command::Update(op) = cmd else {
        return Some(cmd);
    };
    match op {
        Op::Check => check(st, true),
        Op::Install => install(st),
        Op::Notes => {
            if let Some(r) = &st.update.release {
                st.commands.push(Command::OpenUrl(r.page.clone()));
            }
        }
        Op::Later => st.update.visible = false,
        Op::Restart => {
            if let Phase::Ready(exe) = &st.update.phase {
                if let Ok(mut g) = RESTART.lock() {
                    *g = Some(exe.clone());
                }
                st.update.restarting = true;
                st.commands.push(Command::Quit);
            }
        }
    }
    None
}

pub fn on_start<U>(st: &mut AppState<U>) {
    if !st.update.startup {
        return;
    }
    if let Some(exe) = st.update.exe.clone().or_else(|| std::env::current_exe().ok()) {
        cleanup(&exe);
    }
    if st.config.update_mode == UpdateMode::Off {
        return;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if now.saturating_sub(st.config.update_checked) < DAY {
        return;
    }
    st.config.update_checked = now;
    st.touch_config();
    check(st, false);
}

fn spawn<U>(st: &mut AppState<U>, job: impl FnOnce(&dyn Fn(Msg)) + Send + 'static) {
    let tx = st.update.tx.clone();
    let waker = st.waker.clone();
    let r = std::thread::Builder::new()
        .name("iron-sheets-update".into())
        .spawn(move || {
            job(&|m| {
                let _ = tx.send(m);
                waker.wake();
            })
        });
    if let Err(e) = r {
        st.update.phase = Phase::Failed(e.to_string());
        st.update.visible = true;
    }
}

fn check<U>(st: &mut AppState<U>, manual: bool) {
    let u = &mut st.update;
    if u.busy() || matches!(u.phase, Phase::Ready(_)) {
        u.visible |= manual;
        u.manual |= manual;
        return;
    }
    u.phase = Phase::Checking;
    u.release = None;
    u.manual = manual;
    u.visible = manual;
    let fetch = u.fetch.clone().unwrap_or_else(http);
    let exe = u.exe.clone().or_else(|| std::env::current_exe().ok());
    spawn(st, move |send| send(Msg::Checked(latest(&*fetch, exe.as_deref()))));
}

fn install<U>(st: &mut AppState<U>) {
    let u = &mut st.update;
    let Some(rel) = u.release.clone() else { return };
    if u.busy() || matches!(u.phase, Phase::Ready(_)) {
        return;
    }
    let exe = u.exe.clone().or_else(|| std::env::current_exe().ok());
    let (true, Some(asset), Some(sums), Some(exe)) = (u.installable, rel.asset, rel.sums, exe)
    else {
        st.commands.push(Command::OpenUrl(rel.page));
        return;
    };
    u.phase = Phase::Downloading(0);
    u.visible = true;
    let fetch = u.fetch.clone().unwrap_or_else(http);
    spawn(st, move |send| {
        let r = download_and_replace(&*fetch, &asset, &sums, &exe, &mut |p| {
            send(Msg::Progress(p));
        });
        send(Msg::Installed(r.map(|()| exe)));
    });
}

pub fn poll<U>(st: &mut AppState<U>) {
    if st.update.restarting
        && !st.quit_ok
        && st.dialogs.current.is_none()
        && st.commands.is_empty()
    {
        st.update.restarting = false;
        if let Ok(mut g) = RESTART.lock() {
            *g = None;
        }
    }
    let msgs: Vec<Msg> = st.update.rx.try_iter().collect();
    for m in msgs {
        let u = &mut st.update;
        match m {
            Msg::Checked(Ok((rel, ok))) => {
                u.installable = ok;
                if !newer(&rel.version, CURRENT) {
                    u.phase = Phase::Idle;
                    u.visible = false;
                    if u.manual {
                        st.status.info(fill(
                            tr("iron sheets {version} is up to date"),
                            &[("version", CURRENT)],
                        ));
                    }
                    continue;
                }
                u.release = Some(rel);
                u.phase = Phase::Available;
                u.visible = true;
                if st.config.update_mode == UpdateMode::Auto && ok {
                    install(st);
                }
            }
            Msg::Checked(Err(e)) if !u.manual => {
                u.phase = Phase::Idle;
                if e == tr(NO_RELEASE) {
                    continue;
                }
                st.status.error(fill(
                    tr("Update check failed: {error}"),
                    &[("error", &e)],
                ));
            }
            Msg::Checked(Err(e)) | Msg::Installed(Err(e)) => {
                u.phase = Phase::Failed(e);
                u.visible = true;
            }
            Msg::Progress(p) => {
                if let Phase::Downloading(_) = u.phase {
                    u.phase = Phase::Downloading(p);
                }
            }
            Msg::Installed(Ok(exe)) => {
                u.phase = Phase::Ready(exe);
                u.visible = true;
            }
        }
    }
}

pub fn api_url() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

pub fn http() -> Fetch {
    Arc::new(|url: &str, progress: Progress| {
        let tls = ureq::native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
        let agent = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .user_agent(concat!("iron-sheets/", env!("CARGO_PKG_VERSION")))
            .build();
        let mut req = agent.get(url);
        if url.starts_with("https://api.github.com/") {
            req = req.set("Accept", "application/vnd.github+json");
        }
        let resp = req.call().map_err(|e| match e {
            ureq::Error::Status(404, _) if url == api_url() => tr(NO_RELEASE).to_string(),
            e => e.to_string(),
        })?;
        let total = resp
            .header("Content-Length")
            .and_then(|v| v.parse().ok());
        let mut reader = resp.into_reader().take(MAX_BYTES + 1);
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 << 10];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    progress(out.len() as u64, total);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        if out.len() as u64 > MAX_BYTES {
            return Err(tr("the download is larger than 256 MB").into());
        }
        Ok(out)
    })
}

fn latest(
    fetch: &FetchFn,
    exe: Option<&Path>,
) -> Result<(Release, bool), String> {
    let body = fetch(&api_url(), &mut |_, _| {})?;
    let rel = parse_release(&body)?;
    let ok = rel.asset.is_some()
        && rel.sums.is_some()
        && exe.is_some_and(|e| {
            cleanup(e);
            can_replace(e)
        });
    Ok((rel, ok))
}

pub fn parse_release(body: &[u8]) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let version = v["tag_name"]
        .as_str()
        .ok_or_else(|| tr("the release has no version tag").to_string())?;
    let url = |name: &str| {
        v["assets"].as_array()?.iter().find_map(|a| {
            (a["name"].as_str() == Some(name))
                .then(|| a["browser_download_url"].as_str().map(str::to_string))
                .flatten()
        })
    };
    Ok(Release {
        version: version.trim_start_matches('v').to_string(),
        page: v["html_url"]
            .as_str()
            .map_or_else(|| format!("https://github.com/{REPO}/releases/latest"), str::to_string),
        asset: ASSET.and_then(url),
        sums: url(SUMS),
    })
}

fn parse_version(v: &str) -> Option<([u64; 3], Option<&str>)> {
    let v = v.trim().trim_start_matches('v');
    let v = v.split('+').next()?;
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let mut out = [0u64; 3];
    for (i, part) in core.split('.').enumerate() {
        *out.get_mut(i)? = part.parse().ok()?;
    }
    Some((out, pre))
}

pub fn newer(latest: &str, current: &str) -> bool {
    let (Some((a, ap)), Some((b, bp))) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    match a.cmp(&b) {
        std::cmp::Ordering::Equal => match (ap, bp) {
            (None, Some(_)) => true,
            (Some(x), Some(y)) => pre_cmp(x, y).is_gt(),
            _ => false,
        },
        o => o.is_gt(),
    }
}

fn pre_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| {
        let n = s.parse::<u64>();
        (n.is_err(), n.unwrap_or(0), s.to_string())
    };
    a.split('.').map(key).cmp(b.split('.').map(key))
}

pub fn expected_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    use std::fmt::Write;
    sha2::Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

pub fn download_and_replace(
    fetch: &FetchFn,
    asset_url: &str,
    sums_url: &str,
    exe: &Path,
    progress: &mut dyn FnMut(u8),
) -> Result<(), String> {
    let asset = ASSET.unwrap_or_default();
    let sums = fetch(sums_url, &mut |_, _| {})?;
    let want = expected_sum(&String::from_utf8_lossy(&sums), asset).ok_or_else(|| {
        fill(
            tr("{file} lists no checksum for {asset}"),
            &[("file", SUMS), ("asset", asset)],
        )
    })?;
    let mut last = 0u8;
    let bytes = fetch(asset_url, &mut |got, total| {
        if let Some(t) = total.filter(|t| *t > 0) {
            let p = (got.saturating_mul(100) / t).min(100) as u8;
            if p != last {
                last = p;
                progress(p);
            }
        }
    })?;
    let got = sha256_hex(&bytes);
    if got != want {
        return Err(fill(
            tr("the download does not match its checksum (expected {want}, got {got})"),
            &[("want", &want), ("got", &got)],
        ));
    }
    replace(exe, &bytes)
}

fn sibling(exe: &Path, ext: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(ext);
    PathBuf::from(s)
}

fn managed(exe: &Path) -> bool {
    !exe.starts_with("/usr/local")
        && ["/usr", "/nix", "/snap", "/app", "/var/lib/flatpak"]
            .iter()
            .any(|p| exe.starts_with(p))
}

pub fn can_replace(exe: &Path) -> bool {
    let Some(dir) = exe.parent().filter(|_| !managed(exe)) else {
        return false;
    };
    let probe = dir.join(".iron-sheets-update-probe");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn cleanup(exe: &Path) {
    let _ = std::fs::remove_file(sibling(exe, ".old"));
}

pub fn replace(exe: &Path, bytes: &[u8]) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let new = sibling(exe, ".new");
    let old = sibling(exe, ".old");
    let staged = std::fs::write(&new, bytes)
        .and_then(|()| std::fs::set_permissions(&new, std::fs::metadata(exe)?.permissions()));
    if let Err(e) = staged {
        let _ = std::fs::remove_file(&new);
        return Err(io(e));
    }
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(io(e));
    }
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&new);
        return Err(io(e));
    }
    let _ = std::fs::remove_file(&old);
    Ok(())
}

#[cfg(test)]
mod tests;
