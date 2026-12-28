use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, Ordering};

static REAL: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(crate) static LAUNCHED: std::sync::Mutex<Vec<std::ffi::OsString>> =
    std::sync::Mutex::new(Vec::new());

pub fn allow_other_programs() {
    REAL.store(true, Ordering::Relaxed);
}

pub fn allowed() -> bool {
    REAL.load(Ordering::Relaxed)
}

#[allow(clippy::disallowed_methods)]
pub(crate) fn launch(target: impl AsRef<OsStr>) -> std::io::Result<()> {
    let target = target.as_ref();
    #[cfg(test)]
    {
        if let Ok(mut l) = LAUNCHED.lock() {
            l.push(target.to_owned());
        }
        if target.to_string_lossy().contains("slow-to-open") {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if target.to_string_lossy().contains("fail-to-open") {
            return Err(std::io::Error::other("no opener"));
        }
    }
    if allowed() {
        open::that_detached(target)
    } else {
        Ok(())
    }
}
