use eframe::egui;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

const GRACE: Duration = Duration::from_secs(10);

static ASKED: AtomicI32 = AtomicI32::new(0);

fn is_ignored(status: &str, signal: i32) -> bool {
    let mask = status.lines().find_map(|l| l.strip_prefix("SigIgn:"));
    mask.and_then(|m| u64::from_str_radix(m.trim(), 16).ok())
        .is_some_and(|m| m & 1 << (signal - 1) != 0)
}

pub fn watch(ctx: egui::Context) -> std::io::Result<()> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let ours = [SIGTERM, SIGHUP, SIGINT].into_iter();
    let ours = ours.filter(|s| !is_ignored(&status, *s));
    let mut signals = signal_hook::iterator::Signals::new(ours)?;
    let wait = move || {
        if let Some(signal) = signals.forever().next() {
            ASKED.store(signal, Ordering::Relaxed);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            std::thread::sleep(GRACE);
            let _ = signal_hook::low_level::emulate_default_handler(signal);
        }
    };
    let thread = std::thread::Builder::new().name("iron-sheets-signals".into());
    thread.spawn(wait).map(drop)
}

pub fn asked() -> Option<i32> {
    Some(ASKED.load(Ordering::Relaxed)).filter(|s| *s != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_the_starting_program_ignores_stays_ignored() {
        let nohup = "Name:\tiron-sheets\nSigBlk:\t0000000000000000\nSigIgn:\t0000000000001001\n";
        assert!(is_ignored(nohup, SIGHUP));
        assert!(!is_ignored(nohup, SIGTERM) && !is_ignored(nohup, SIGINT));
        assert!(!is_ignored("", SIGHUP));
    }
}
