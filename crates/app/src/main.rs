#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[cfg(feature = "ui-egui")]
use iron_sheets::{AppOptions, RunArgs};
#[cfg(feature = "ui-egui")]
use std::ffi::OsString;
#[cfg(feature = "ui-egui")]
use std::path::PathBuf;
#[cfg(feature = "ui-egui")]
use std::time::Instant;

#[cfg(feature = "ui-egui")]
const HELP: &str = "iron sheets - Markdown and Typst notes\n\nUSAGE: iron-sheets [PATH...] [--workspace NAME] [--new-window] [--bench-startup[=full]] [--screenshot FILE] [--settings] [--help] [--version]\n\n  PATH            folder: open as workspace roots; file: open as tab, in the running iron sheets if there is one\n  --workspace N   workspace name to open or create, always in a new window\n  --new-window    start a new window even if iron sheets runs already\n  --bench-startup print startup milestones and exit after frame 3; =full: wait until index, tree and watcher are done\n  --screenshot F  save a PNG after a few frames and exit\n  --settings      open the Settings window at start\n  --open-link URL open one iron-sheets:// link (what the system registration runs; takes no other argument)\n";

#[cfg(feature = "ui-egui")]
fn main() -> iron_sheets::RunResult {
    #[cfg(all(feature = "webview", not(windows)))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == iron_sheets::core::webview::HELPER_ARG)
    {
        iron_sheets::webview_helper::run();
    }
    let t0 = Instant::now();
    let mut paths: Vec<PathBuf> = Vec::new();
    let (mut workspace, mut bench, mut bench_full, mut screenshot) = (None, false, false, None);
    let (mut open_settings, mut new_window) = (false, false);
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    let text: Vec<String> = argv
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let argv = match iron_sheets_core::applink::link_argument(&text).map(|r| r.map(PathBuf::from)) {
        Some(Ok(link)) => {
            paths.push(link);
            Vec::new()
        }
        Some(Err(e)) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
        None => argv,
    };
    let mut args = argv.into_iter();
    while let Some(a) = args.next() {
        match a.to_str().unwrap_or_default() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("iron-sheets {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--bench-startup" => bench = true,
            "--bench-startup=full" => (bench, bench_full) = (true, true),
            iron_sheets::core::restart::NEW_WINDOW => new_window = true,
            "--settings" => open_settings = true,
            "--workspace" => workspace = args.next().and_then(|w| w.into_string().ok()),
            "--screenshot" => screenshot = args.next().map(PathBuf::from),
            s if s.starts_with("--") => {
                eprintln!("unknown option {s}\n\n{HELP}");
                std::process::exit(2);
            }
            _ => paths.push(PathBuf::from(a)),
        }
    }
    iron_sheets::core::i18n::use_system_locale();
    iron_sheets::core::opener::allow_other_programs();
    let dirs = iron_sheets_core::paths::AppDirs::discover();
    let plain = workspace.is_none() && !bench && screenshot.is_none() && !open_settings;
    if plain && !new_window && hand_over(&dirs, &paths) {
        return Ok(());
    }
    let crash_log = dirs.crash_log();
    iron_sheets_core::crash::log_panics(crash_log.clone());
    let (config, config_base, config_error) =
        iron_sheets_core::config::AppConfig::load_with_base(&dirs);
    if bench {
        println!(
            "MILESTONE config loaded {:.1}",
            t0.elapsed().as_secs_f32() * 1000.0
        );
    }
    let interactive = !bench && screenshot.is_none();
    let opts = AppOptions {
        dirs,
        config,
        config_base,
        start: t0,
        paths,
        workspace,
        print_milestones: bench,
        index_start_timeout: std::time::Duration::from_secs(1),
        config_error,
        counts: interactive,
        system_animations: iron_sheets::os_motion::animations_enabled,
        system_contrast: iron_sheets::os_motion::high_contrast,
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        iron_sheets::run(RunArgs {
            opts,
            bench,
            bench_full,
            screenshot,
            open_settings,
        })
    }));
    if interactive {
        let why = match &r {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e.to_string()),
            Err(panic) => Some(iron_sheets_core::crash::panic_text(panic.as_ref())),
        };
        if let Some(why) = why {
            let reason = format!("{why}\n\n{}", iron_sheets::app::take_rescued());
            let reason = reason.trim_end();
            iron_sheets::dialogs::show_stopped(reason, &crash_log);
        }
    }
    let r = r.unwrap_or_else(|_| std::process::exit(101));
    iron_sheets::core::restart::restart_if_requested();
    r
}

#[cfg(feature = "ui-egui")]
fn hand_over(dirs: &iron_sheets_core::paths::AppDirs, paths: &[PathBuf]) -> bool {
    let items: Option<Vec<String>> = paths
        .iter()
        .map(|p| match p.to_str()? {
            l if iron_sheets_core::applink::is_app_link(l) => Some(l.to_string()),
            _ if p.is_dir() => None,
            _ => Some(std::path::absolute(p).ok()?.to_str()?.to_string()),
        })
        .collect();
    items.is_some_and(|items| {
        let items: Vec<&str> = items.iter().map(String::as_str).collect();
        !items.is_empty() && iron_sheets_core::handoff::hand_over(&dirs.handoff(), &items)
    })
}

#[cfg(not(feature = "ui-egui"))]
fn main() {}
