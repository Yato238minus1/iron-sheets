use super::*;
use crate::test_support::state_with;
use std::time::Instant;

const NAME: &str = match ASSET {
    Some(a) => a,
    None => "unsupported",
};

const BIN: &[u8] = b"new build";

fn release_json(version: &str, with_asset: bool) -> Vec<u8> {
    let assets = if with_asset {
        format!(
            r#"[{{"name":"{NAME}","browser_download_url":"https://dl/{NAME}"}},
               {{"name":"{SUMS}","browser_download_url":"https://dl/{SUMS}"}},
               {{"name":"other.zip","browser_download_url":"https://dl/other.zip"}}]"#
        )
    } else {
        "[]".into()
    };
    format!(r#"{{"tag_name":"v{version}","html_url":"https://rel/page","assets":{assets}}}"#)
        .into_bytes()
}

fn stub(version: &'static str, bin: &'static [u8]) -> Fetch {
    Arc::new(move |url: &str, progress: Progress| {
        if url == api_url() {
            Ok(release_json(version, true))
        } else if url.ends_with(SUMS) {
            Ok(format!(
                "{}  {NAME}\n{}  other.zip\n",
                sha256_hex(BIN),
                "0".repeat(64)
            )
            .into_bytes())
        } else if url.ends_with(NAME) {
            progress(bin.len() as u64 / 2, Some(bin.len() as u64));
            progress(bin.len() as u64, Some(bin.len() as u64));
            Ok(bin.to_vec())
        } else {
            Err(format!("unexpected {url}"))
        }
    })
}

fn fake_exe(dir: &Path) -> PathBuf {
    let exe = dir.join("bin").join("iron-sheets");
    std::fs::create_dir_all(exe.parent().expect("parent")).expect("mkdir");
    std::fs::write(&exe, b"old build").expect("exe");
    exe
}

fn run<U>(st: &mut AppState<U>, op: Op) {
    assert!(execute(st, Command::Update(op)).is_none());
}

fn wait<U>(st: &mut AppState<U>, done: impl Fn(&Phase) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        poll(st);
        if done(&st.update.phase) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("phase stuck at {:?}", st.update.phase);
}

#[test]
fn versions_compare_as_semver() {
    assert!(newer("0.2.0", "0.1.0"));
    assert!(newer("v1.0.0", "0.9.9"));
    assert!(newer("0.1.10", "0.1.9"));
    assert!(newer("0.1.0", "0.1.0-rc.1"));
    assert!(newer("0.1.0-rc.2", "0.1.0-rc.1"));
    assert!(newer("1.2", "1.1.9"));
    assert!(newer("1.0.0-rc.10", "1.0.0-rc.9"));
    assert!(newer("1.0.0-beta", "1.0.0-alpha.5"));
    assert!(newer("1.0.0-rc.1.1", "1.0.0-rc.1"));
    assert!(!newer("1.0.0+build-1", "1.0.0"));
    assert!(!newer("0.1.0", "0.1.0"));
    assert!(!newer("0.1.0-rc.1", "0.1.0"));
    assert!(!newer("0.0.9", "0.1.0"));
    assert!(!newer("latest", "0.1.0"));
    assert!(!newer("1.2.3.4", "0.1.0"));
}

#[test]
fn the_release_gives_this_platforms_asset_and_the_sums_file() {
    let r = parse_release(&release_json("1.2.3", true)).expect("parsed");
    assert_eq!(
        r,
        Release {
            version: "1.2.3".into(),
            page: "https://rel/page".into(),
            asset: Some(format!("https://dl/{NAME}")),
            sums: Some(format!("https://dl/{SUMS}")),
        }
    );
    let r = parse_release(br#"{"tag_name":"v2.0.0","assets":[]}"#).expect("parsed");
    assert_eq!((r.asset, r.sums), (None, None));
    assert!(r.page.contains(REPO));
    assert!(parse_release(b"{}").is_err());
    assert!(parse_release(b"<html>").is_err());
}

#[test]
fn checksum_lines_are_read_in_sha256sum_format() {
    let h = sha256_hex(b"abc");
    assert_eq!(
        h,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let sums = format!("{h}  a.tar.gz\n{}  *{NAME}\n", h.to_uppercase());
    assert_eq!(expected_sum(&sums, NAME), Some(h.clone()));
    assert_eq!(expected_sum(&sums, "a.tar.gz"), Some(h));
    assert_eq!(expected_sum(&sums, "missing"), None);
    assert_eq!(expected_sum("xyz  name", "name"), None);
}

#[test]
fn replace_swaps_the_file_and_keeps_its_permissions() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe = fake_exe(dir.path());
    let mut perm = std::fs::metadata(&exe).expect("meta").permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&exe, perm).expect("perm");
    replace(&exe, BIN).expect("replaced");
    assert_eq!(std::fs::read(&exe).expect("read"), BIN);
    assert!(
        std::fs::metadata(&exe)
            .expect("meta")
            .permissions()
            .readonly()
    );
    assert!(!sibling(&exe, ".new").exists() && !sibling(&exe, ".old").exists());
    assert!(replace(&dir.path().join("missing"), BIN).is_err());
    assert!(!sibling(&dir.path().join("missing"), ".new").exists());
}

#[test]
fn a_bad_checksum_leaves_the_executable_alone() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe = fake_exe(dir.path());
    let fetch = stub("9.0.0", b"tampered");
    let mut seen = Vec::new();
    let err = download_and_replace(&*fetch, NAME, SUMS, &exe, &mut |p| seen.push(p))
        .expect_err("mismatch");
    assert!(err.contains("checksum"), "{err}");
    assert_eq!(std::fs::read(&exe).expect("read"), b"old build");
    let no_sum: Fetch = Arc::new(|_: &str, _: Progress| Ok(b"nothing".to_vec()));
    assert!(download_and_replace(&*no_sum, NAME, SUMS, &exe, &mut |_| {}).is_err());
    let fetch = stub("9.0.0", BIN);
    let mut seen = Vec::new();
    download_and_replace(&*fetch, NAME, SUMS, &exe, &mut |p| seen.push(p)).expect("ok");
    assert_eq!(seen, [44, 100], "4 of 9 bytes, then all");
    assert_eq!(std::fs::read(&exe).expect("read"), BIN);
}

#[cfg(windows)]
#[test]
fn replace_swaps_a_running_program_twice() {
    let dir = tempfile::tempdir().expect("tmp");
    let exe = dir.path().join("app.exe");
    let system = std::env::var_os("SystemRoot").expect("set");
    std::fs::copy(Path::new(&system).join("System32").join("PING.EXE"), &exe).expect("copy");
    let mut running = std::process::Command::new(&exe)
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("spawn");
    let first = replace(&exe, b"first");
    let second = replace(&exe, b"second");
    let _ = running.kill();
    let _ = running.wait();
    assert_eq!((first, second), (Ok(()), Ok(())));
    assert_eq!(std::fs::read(&exe).expect("read"), b"second");
    assert!(!sibling(&exe, ".new").exists());
}

#[test]
fn package_manager_paths_and_missing_folders_are_not_replaced() {
    assert!(!can_replace(Path::new("/usr/bin/iron-sheets")));
    assert!(!can_replace(Path::new("/nix/store/x/bin/iron-sheets")));
    assert!(!can_replace(Path::new("/no/such/dir/iron-sheets")));
    let dir = tempfile::tempdir().expect("tmp");
    assert!(can_replace(&fake_exe(dir.path())));
}

#[test]
fn check_then_install_then_restart() {
    let (dir, mut st) = state_with(&[]);
    let exe = fake_exe(dir.path());
    std::fs::write(sibling(&exe, ".old"), b"left over").expect("old");
    st.update.set_exe(exe.clone());
    st.update.set_fetch(stub("99.0.0", BIN));
    run(&mut st, Op::Check);
    assert_eq!(st.update.phase, Phase::Checking);
    assert!(st.update.visible);
    wait(&mut st, |p| *p == Phase::Available);
    assert!(st.update.installable && st.update.visible);
    assert!(!sibling(&exe, ".old").exists(), "leftovers are removed");
    assert_eq!(
        st.update.release.as_ref().map(|r| r.version.as_str()),
        Some("99.0.0")
    );
    run(&mut st, Op::Notes);
    assert!(matches!(st.commands.pop(), Some(Command::OpenUrl(u)) if u == "https://rel/page"));
    run(&mut st, Op::Install);
    wait(&mut st, |p| matches!(p, Phase::Ready(_)));
    assert_eq!(std::fs::read(&exe).expect("read"), BIN);
    let _serial = crate::restart::SERIAL.lock();
    run(&mut st, Op::Restart);
    assert!(matches!(st.commands.pop(), Some(Command::Quit)));
    st.commands.clear();
    st.quit_ok = true;
    crate::restart::poll(&mut st);
    assert_eq!(
        crate::restart::RESTART.lock().expect("lock").take(),
        Some((
            exe,
            crate::instances::window_args(&st.workspace.name).to_vec()
        ))
    );
    run(&mut st, Op::Later);
    assert!(!st.update.visible);
}

#[test]
fn up_to_date_is_a_status_message_and_a_failed_check_offers_retry() {
    let (_dir, mut st) = state_with(&[]);
    st.update.set_fetch(stub(CURRENT, BIN));
    run(&mut st, Op::Check);
    wait(&mut st, |p| *p == Phase::Idle);
    assert!(!st.update.visible && st.update.release.is_none());
    assert!(
        st.status
            .current()
            .is_some_and(|m| m.text.contains("up to date"))
    );
    st.update
        .set_fetch(Arc::new(|_: &str, _: Progress| Err("offline".to_string())));
    run(&mut st, Op::Check);
    wait(&mut st, |p| matches!(p, Phase::Failed(_)));
    assert_eq!(st.update.phase, Phase::Failed("offline".into()));
    assert!(st.update.visible);
}

#[test]
fn without_a_writable_install_the_release_page_opens() {
    let (_dir, mut st) = state_with(&[]);
    st.update.set_exe(PathBuf::from("/usr/bin/iron-sheets"));
    st.update.set_fetch(stub("99.0.0", BIN));
    run(&mut st, Op::Check);
    wait(&mut st, |p| *p == Phase::Available);
    assert!(!st.update.installable);
    run(&mut st, Op::Install);
    assert_eq!(st.update.phase, Phase::Available);
    assert!(matches!(st.commands.pop(), Some(Command::OpenUrl(u)) if u == "https://rel/page"));
}

#[test]
fn startup_checks_once_a_day_and_installs_in_auto_mode() {
    let (dir, mut st) = state_with(&[]);
    let exe = fake_exe(dir.path());
    st.update.set_exe(exe.clone());
    st.update.set_fetch(stub("99.0.0", BIN));
    on_start(&mut st);
    assert_eq!(
        st.update.phase,
        Phase::Idle,
        "off until the binary enables it"
    );
    st.update.startup = true;
    st.config.update_mode = UpdateMode::Off;
    on_start(&mut st);
    assert_eq!(st.update.phase, Phase::Idle);
    st.config.update_mode = UpdateMode::Auto;
    on_start(&mut st);
    assert!(st.config.update_checked > 0 && st.config_dirty_at.is_some());
    assert!(!st.update.visible, "a background check shows nothing yet");
    wait(&mut st, |p| matches!(p, Phase::Ready(_)));
    assert_eq!(std::fs::read(&exe).expect("read"), BIN);
    st.update.phase = Phase::Idle;
    on_start(&mut st);
    assert_eq!(st.update.phase, Phase::Idle, "checked less than a day ago");
}

#[test]
fn a_failed_background_check_is_only_a_status_error() {
    let (_dir, mut st) = state_with(&[]);
    st.update.startup = true;
    st.update
        .set_fetch(Arc::new(|_: &str, _: Progress| Err("offline".to_string())));
    on_start(&mut st);
    wait(&mut st, |p| *p == Phase::Idle);
    assert!(!st.update.visible);
    assert!(
        st.status
            .current()
            .is_some_and(|m| m.error && m.text.contains("offline"))
    );
}

#[test]
fn no_release_yet_is_silent_at_startup_and_reported_when_asked() {
    let no_release: Fetch = Arc::new(|_: &str, _: Progress| Err(tr(NO_RELEASE).to_string()));
    let (_dir, mut st) = state_with(&[]);
    st.update.startup = true;
    st.update.set_fetch(no_release.clone());
    on_start(&mut st);
    wait(&mut st, |p| *p == Phase::Idle);
    assert!(!st.update.visible);
    assert!(st.status.current().is_none(), "startup stays silent");
    run(&mut st, Op::Check);
    wait(&mut st, |p| matches!(p, Phase::Failed(_)));
    assert!(st.update.visible, "a manual check reports it");
    assert_eq!(st.update.phase, Phase::Failed(tr(NO_RELEASE).to_string()));
}

#[test]
fn asset_name_matches_build_flavor_and_startup_cleans_leftover_old() {
    #[cfg(all(any(windows, target_os = "linux"), target_arch = "x86_64"))]
    {
        assert_eq!(NAME.starts_with("iron-sheets-full-"), FULL);
        assert_eq!(NAME.starts_with("iron-sheets-opinionated-"), OPINIONATED);
    }
    let (dir, mut st) = state_with(&[]);
    let exe = fake_exe(dir.path());
    let old = sibling(&exe, ".old");
    std::fs::write(&old, b"previous").expect("old");
    st.update.set_exe(exe);
    st.update.startup = true;
    st.config.update_mode = UpdateMode::Off;
    on_start(&mut st);
    assert!(!old.exists(), "leftover .old removed on startup");
}
