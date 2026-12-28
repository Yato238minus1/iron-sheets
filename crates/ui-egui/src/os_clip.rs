use crate::preview::markdown::rich::{Current, Rich};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded, unbounded};
use iron_sheets_app_core::i18n::tr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type Read = Box<dyn FnOnce() + Send>;

const SETTLE: Duration = Duration::from_millis(50);
const WAIT: Duration = Duration::from_secs(5);
#[cfg(target_os = "linux")]
const X11_REQUEST: usize = (16 << 20) - 4096;

fn open() -> Result<arboard::Clipboard, String> {
    arboard::Clipboard::new().map_err(|e| e.to_string())
}

pub fn copy_files(paths: &[PathBuf]) -> Result<(), String> {
    open()?.set().file_list(paths).map_err(|e| e.to_string())
}

#[cfg(all(target_os = "linux", feature = "wayland"))]
fn data_control() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && wl_clipboard_rs::utils::is_primary_selection_supported().is_ok()
}

#[cfg(all(target_os = "linux", not(feature = "wayland")))]
fn data_control() -> bool {
    false
}

pub fn rich_room() -> usize {
    #[cfg(target_os = "linux")]
    if !data_control() {
        return 11 << 20;
    }
    32 << 20
}

#[cfg(all(target_os = "linux", feature = "wayland"))]
fn copy_picture(r: &Rich, png: &[u8]) -> Result<(), String> {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};
    let part = |data: &[u8], mime_type| MimeSource {
        source: Source::Bytes(data.into()),
        mime_type,
    };
    let html = MimeType::Specific("text/html".into());
    let picture = MimeType::Specific("image/png".into());
    Options::new()
        .copy_multi(vec![
            part(r.plain.as_bytes(), MimeType::Text),
            part(r.html.as_bytes(), html),
            part(png, picture),
        ])
        .map_err(|e| e.to_string())
}

fn write_rich(r: Rich, limited: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if limited && r.html.len() > X11_REQUEST {
        return Err(tr("too large for this clipboard").into());
    }
    #[cfg(all(target_os = "linux", feature = "wayland"))]
    if let Some(png) = r.png.as_ref().filter(|_| !limited)
        && copy_picture(&r, png).is_ok()
    {
        return Ok(());
    }
    let set = open()?.set().html(r.html, Some(r.plain));
    set.map_err(|e| e.to_string())
}

pub fn copy_rich(r: Rich, current: Current) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    let limited = !data_control();
    #[cfg(not(target_os = "linux"))]
    let limited = false;
    std::thread::sleep(SETTLE);
    let read = || open().ok()?.get_text().ok();
    upgrade(r.plain.clone(), current, read, move || {
        write_rich(r, limited)
    })
}

fn upgrade(
    plain: String,
    current: Current,
    mut read: impl FnMut() -> Option<String> + Send + 'static,
    set: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<bool, String> {
    let waiting = Arc::new(AtomicBool::new(true));
    let still = waiting.clone();
    let unreadable = || Err(tr("the clipboard cannot be read").into());
    let newest = current.clone();
    let done = read_async(move || {
        let wanted = || still.load(Ordering::SeqCst) && current();
        let mut readable = false;
        for _ in 0..4 {
            if !wanted() {
                break;
            }
            let text = read();
            readable = text.is_some();
            if text.is_some_and(|t| t.replace("\r\n", "\n") == plain) {
                return Some(if wanted() {
                    set().map(|()| true)
                } else {
                    Ok(false)
                });
            }
            std::thread::sleep(SETTLE);
        }
        Some(if readable || !wanted() {
            Ok(false)
        } else {
            unreadable()
        })
    });
    match done.recv_timeout(WAIT) {
        Ok(Some(set)) => set,
        Err(RecvTimeoutError::Timeout) => {
            waiting.store(false, Ordering::SeqCst);
            if newest() { unreadable() } else { Ok(false) }
        }
        _ => Err(tr("the clipboard thread stopped").into()),
    }
}

pub fn html() -> Option<String> {
    let own = iron_sheets_md::to_html::is_own;
    open().ok()?.get().html().ok().filter(|h| !own(h))
}

type Busy = std::sync::Arc<parking_lot::Mutex<Option<Instant>>>;

const STUCK: Duration = Duration::from_secs(2);

fn spawn_reader() -> Option<(Sender<Read>, Busy)> {
    let (jobs, rx) = unbounded::<Read>();
    let busy = Busy::default();
    let b = busy.clone();
    std::thread::Builder::new()
        .name("iron-sheets-clipboard".into())
        .spawn(move || {
            for job in rx {
                *b.lock() = Some(Instant::now());
                job();
                *b.lock() = None;
            }
        })
        .ok()
        .map(|_| (jobs, busy))
}

pub fn read_async<T: Send + 'static>(
    f: impl FnOnce() -> Option<T> + Send + 'static,
) -> Receiver<Option<T>> {
    static WORKER: parking_lot::Mutex<Option<(Sender<Read>, Busy)>> = parking_lot::Mutex::new(None);
    let (tx, rx) = bounded(1);
    let mut worker = WORKER.lock();
    let stuck = worker
        .as_ref()
        .is_some_and(|(_, b)| b.lock().is_some_and(|t| t.elapsed() > STUCK));
    if worker.is_none() || stuck {
        *worker = spawn_reader();
    }
    let give_up = tx.clone();
    let mut job: Read = Box::new(move || {
        let _ = tx.send(f());
    });
    for _ in 0..2 {
        let Some((w, _)) = worker.as_ref() else { break };
        match w.send(job) {
            Ok(()) => return rx,
            Err(e) => {
                job = e.0;
                *worker = spawn_reader();
            }
        }
    }
    drop(job);
    let _ = give_up.send(None);
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    static ONE_WORKER: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

    #[test]
    fn a_hung_read_does_not_block_later_reads() {
        let _alone = ONE_WORKER.lock();
        let hung = read_async(|| -> Option<String> {
            std::thread::sleep(Duration::from_secs(3600));
            None
        });
        std::thread::sleep(STUCK + Duration::from_millis(200));
        let next = read_async(|| Some(String::from("ok")));
        assert_eq!(
            next.recv_timeout(Duration::from_secs(1)),
            Ok(Some("ok".into()))
        );
        assert!(hung.try_recv().is_err());
    }

    fn run(
        current: impl Fn() -> bool + Send + Sync + 'static,
        read: impl FnMut() -> Option<String> + Send + 'static,
    ) -> (Result<bool, String>, bool) {
        let set = Arc::new(AtomicBool::new(false));
        let was = set.clone();
        let r = upgrade("a\nb".into(), Arc::new(current), read, move || {
            was.store(true, Ordering::SeqCst);
            Ok(())
        });
        let was = set.load(Ordering::SeqCst);
        (r, was)
    }

    #[test]
    fn only_our_own_text_is_upgraded() {
        let _alone = ONE_WORKER.lock();
        assert_eq!(run(|| true, || Some("a\r\nb".into())), (Ok(true), true));
        assert_eq!(run(|| true, || Some("other".into())), (Ok(false), false));
    }

    #[test]
    fn an_unreadable_clipboard_is_an_error_unless_a_newer_copy_was_made() {
        let _alone = ONE_WORKER.lock();
        let (r, set) = run(|| true, || None);
        assert!(r.is_err() && !set);
        assert_eq!(run(|| false, || None), (Ok(false), false));
        let mut n = 0;
        let late = move || {
            n += 1;
            (n > 2).then(|| "a\nb".into())
        };
        assert_eq!(run(|| true, late), (Ok(true), true));
        let hung = || {
            std::thread::sleep(WAIT + Duration::from_secs(1));
            None
        };
        assert!(run(|| true, hung).0.is_err());
    }

    #[test]
    fn a_copy_made_during_the_check_is_kept() {
        let _alone = ONE_WORKER.lock();
        let newer = Arc::new(AtomicBool::new(false));
        let n = newer.clone();
        let r = run(
            move || !newer.load(Ordering::SeqCst),
            move || {
                n.store(true, Ordering::SeqCst);
                Some("a\nb".into())
            },
        );
        assert_eq!(r, (Ok(false), false));
    }

    #[test]
    fn a_copy_made_while_waiting_behind_a_slow_read_is_kept() {
        let _alone = ONE_WORKER.lock();
        let newer = Arc::new(AtomicBool::new(false));
        let n = newer.clone();
        let slow = read_async(move || {
            std::thread::sleep(Duration::from_millis(300));
            n.store(true, Ordering::SeqCst);
            Some(())
        });
        let r = run(
            move || !newer.load(Ordering::SeqCst),
            || Some("a\nb".into()),
        );
        assert_eq!(r, (Ok(false), false));
        assert_eq!(slow.recv(), Ok(Some(())));
    }
}
