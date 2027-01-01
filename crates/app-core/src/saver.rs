use crate::platform::Waker;
use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use iron_sheets_core::instance::{locked, save_lock};
use iron_sheets_core::textio::{self, LineEnding};
use iron_sheets_core::untitled::remove_empty;
use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub(crate) struct SaveJob {
    pub path: PathBuf,
    pub text: Arc<str>,
    pub ending: LineEnding,
    pub bom: bool,
    pub version: u64,
    pub mkdir: bool,
    pub remove: bool,
    pub expect: Option<Expect>,
    pub locks: Option<Box<Path>>,
    pub hist: Option<Box<crate::undo_store::HistJob>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Expect {
    pub unreadable: Option<SystemTime>,
    pub len: usize,
    pub hash: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub ending: Option<LineEnding>,
    pub bom: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum OnDisk {
    Changed,
    Locked,
    Same(Option<Style>),
}

const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;

fn is_locked(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

impl Expect {
    fn compare(self, path: &Path) -> OnDisk {
        let gone = |e: io::Error| match e.kind() {
            io::ErrorKind::NotFound => OnDisk::Same(None),
            _ if is_locked(&e) => OnDisk::Locked,
            _ => OnDisk::Changed,
        };
        match std::fs::metadata(path).and_then(|m| m.modified()) {
            Err(e) => gone(e),
            Ok(now) if self.unreadable == Some(now) => OnDisk::Same(None),
            Ok(_) => {
                let most = (self.len as u64).saturating_mul(2).saturating_add(3);
                match textio::load_text_capped(path, most).map_err(io::Error::from) {
                    Ok(l) if l.text.len() == self.len && hash_text(&l.text) == self.hash => {
                        OnDisk::Same(Some(Style {
                            ending: l.text.contains('\n').then_some(l.line_ending),
                            bom: l.bom,
                        }))
                    }
                    Ok(_) => OnDisk::Changed,
                    Err(e) => gone(e),
                }
            }
        }
    }
}

pub(crate) struct SaveDone {
    pub path: PathBuf,
    pub version: u64,
    pub len: usize,
    pub hash: u64,
    pub ending: LineEnding,
    pub bom: bool,
    pub result: io::Result<Option<SystemTime>>,
    pub conflict: bool,
    pub hist_error: Option<String>,
}

pub(crate) fn hash_text(s: &str) -> u64 {
    use std::hash::Hasher;
    let mut h = rustc_hash::FxHasher::default();
    h.write(s.as_bytes());
    h.finish()
}

fn changed_elsewhere() -> io::Error {
    io::Error::other(crate::i18n::tr("the file was changed by another program"))
}

fn write(
    job: &SaveJob,
    conflict: &Cell<bool>,
    style: &Cell<(LineEnding, bool)>,
) -> io::Result<Option<SystemTime>> {
    let check = |file: &Path| match job.expect.map(|e| e.compare(file)) {
        Some(OnDisk::Changed) => {
            conflict.set(true);
            Err(changed_elsewhere())
        }
        Some(OnDisk::Locked) => Err(io::Error::from_raw_os_error(SHARING_VIOLATION)),
        _ => Ok(()),
    };
    if job.remove {
        if !remove_empty(&job.path)? {
            textio::write_checked(&job.path, b"", check)?;
            remove_empty(&job.path)?;
        }
        return Ok(None);
    }
    if let Some(dir) = job.path.parent().filter(|_| job.mkdir) {
        std::fs::create_dir_all(dir)?;
    }
    let restyled = Cell::new(false);
    loop {
        let (ending, bom) = style.get();
        let bytes = textio::encode_text(&job.text, ending, bom);
        let again = Cell::new(false);
        let written = textio::write_checked(&job.path, &bytes, |file| {
            match job.expect.map(|e| e.compare(file)) {
                Some(OnDisk::Changed) => {
                    conflict.set(true);
                    Err(changed_elsewhere())
                }
                Some(OnDisk::Locked) => Err(io::Error::from_raw_os_error(SHARING_VIOLATION)),
                Some(OnDisk::Same(Some(disk))) if !restyled.get() => {
                    let theirs = (disk.ending.unwrap_or(ending), disk.bom);
                    if theirs == (ending, bom) {
                        return Ok(());
                    }
                    style.set(theirs);
                    again.set(true);
                    Err(io::ErrorKind::Interrupted.into())
                }
                _ => Ok(()),
            }
        });
        if !again.get() {
            return written;
        }
        restyled.set(true);
    }
}

pub(crate) fn run(job: SaveJob) -> SaveDone {
    let conflict = Cell::new(false);
    let style = Cell::new((job.ending, job.bom));
    let result = match &job.locks {
        Some(dir) => {
            let file = textio::follow_links(&job.path).unwrap_or_else(|_| job.path.clone());
            locked(&save_lock(dir, &file), || write(&job, &conflict, &style))
        }
        None => write(&job, &conflict, &style),
    };
    let hist_error = match (&job.hist, &result) {
        (Some(h), Ok(mtime)) => crate::undo_store::write(h, &job.path, &job.text, *mtime)
            .err()
            .map(|e| e.to_string()),
        _ => None,
    };
    SaveDone {
        hist_error,
        conflict: conflict.get(),
        len: job.text.len(),
        hash: hash_text(&job.text),
        ending: style.get().0,
        bom: style.get().1,
        path: job.path,
        version: job.version,
        result,
    }
}

pub(crate) enum Job {
    Save(SaveJob),
    Check(PathBuf, Option<Expect>),
}

pub(crate) enum Done {
    Saved(SaveDone),
    Checked(PathBuf, io::Result<SystemTime>, OnDisk),
}

#[derive(Default)]
pub(crate) struct Saver {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Done>>,
    thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(test)]
    pub fail_spawn: bool,
}

#[allow(clippy::result_large_err)]
impl Saver {
    pub fn send(&mut self, job: SaveJob, waker: &Arc<dyn Waker>) -> Result<(), SaveJob> {
        match self.push(Job::Save(job), waker) {
            Err(Job::Save(j)) => Err(j),
            _ => Ok(()),
        }
    }

    pub fn check(&mut self, path: PathBuf, expect: Option<Expect>, waker: &Arc<dyn Waker>) -> bool {
        self.push(Job::Check(path, expect), waker).is_ok()
    }

    fn push(&mut self, job: Job, waker: &Arc<dyn Waker>) -> Result<(), Job> {
        #[cfg(test)]
        if self.fail_spawn && self.tx.is_none() {
            return Err(job);
        }
        if self.tx.is_none() {
            let (tx, jobs) = unbounded::<Job>();
            let (done_tx, rx) = unbounded();
            let w = waker.clone();
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-save".into())
                .spawn(move || {
                    for job in jobs {
                        let done = match job {
                            Job::Save(j) => Done::Saved(run(j)),
                            Job::Check(p, expect) => {
                                let m = std::fs::metadata(&p).and_then(|m| m.modified());
                                let found = expect.map_or(OnDisk::Changed, |e| e.compare(&p));
                                Done::Checked(p, m, found)
                            }
                        };
                        if done_tx.send(done).is_err() {
                            return;
                        }
                        w.wake();
                    }
                });
            match spawned {
                Ok(h) => (self.tx, self.rx, self.thread) = (Some(tx), Some(rx), Some(h)),
                Err(_) => return Err(job),
            }
        }
        let Some(tx) = &self.tx else { return Err(job) };
        tx.send(job).map_err(|e| e.0)
    }

    #[cfg(test)]
    pub fn die(&mut self) {
        self.rx = Some(unbounded().1);
    }

    pub fn recv(&self) -> Option<Done> {
        self.rx.as_ref()?.recv().ok()
    }

    pub fn try_recv(&self) -> Result<Done, TryRecvError> {
        self.rx.as_ref().map_or(
            Err(TryRecvError::Empty),
            crossbeam_channel::Receiver::try_recv,
        )
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(e: Expect, p: &Path) -> bool {
        matches!(e.compare(p), OnDisk::Changed)
    }

    fn expect(text: &str) -> Expect {
        Expect {
            unreadable: None,
            len: text.len(),
            hash: hash_text(text),
        }
    }

    #[test]
    fn what_the_app_wrote_is_unchanged_and_anything_bigger_or_binary_is_changed() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("n.md");
        for text in ["", "\n\n\n", "a\0b\nc\n"] {
            std::fs::write(&p, textio::encode_text(text, LineEnding::Crlf, true)).unwrap();
            assert!(!changed(expect(text), &p), "{text:?}");
        }
        std::fs::write(&p, "a\0b").unwrap();
        assert!(changed(expect("abc"), &p));
        let file = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        file.set_len(crate::docs::MAX_TEXT_BYTES + 1).unwrap();
        assert!(changed(expect("abc"), &p));
    }

    #[test]
    fn of_two_windows_that_save_at_once_one_wins_and_one_is_told() {
        let t = tempfile::tempdir().unwrap();
        let (p, locks) = (t.path().join("n.md"), t.path().join("locks"));
        let other = t.path().join(if cfg!(unix) { "link.md" } else { "n.md" });
        #[cfg(unix)]
        std::os::unix::fs::symlink("n.md", &other).unwrap();
        for _ in 0..40 {
            std::fs::write(&p, "base").unwrap();
            let gate = std::sync::Barrier::new(2);
            let save = |path: &Path, text: &str| {
                let job = SaveJob {
                    expect: Some(Expect {
                        unreadable: None,
                        len: 4,
                        hash: hash_text("base"),
                    }),
                    locks: Some(locks.as_path().into()),
                    path: path.into(),
                    text: text.into(),
                    ending: LineEnding::Lf,
                    bom: false,
                    version: 1,
                    mkdir: false,
                    remove: false,
                    hist: None,
                };
                gate.wait();
                run(job)
            };
            let (a, b) = std::thread::scope(|s| {
                let a = s.spawn(|| save(&p, "one"));
                let b = s.spawn(|| save(&other, "two"));
                (a.join().unwrap(), b.join().unwrap())
            });
            assert!(a.conflict != b.conflict && a.result.is_ok() != b.result.is_ok());
            let kept = if b.conflict { "one" } else { "two" };
            assert_eq!(std::fs::read_to_string(&p).unwrap(), kept);
        }
        let used = std::fs::read_dir(&locks).unwrap().count();
        assert_eq!(used, 1, "a note and a link to it share their lock");
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_is_a_conflict_and_a_missing_one_is_not() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("n.md");
        let e = Expect {
            unreadable: None,
            len: 4,
            hash: hash_text("mine"),
        };
        assert!(!changed(e, &p));
        std::fs::write(&p, "mine").unwrap();
        assert!(!changed(e, &p), "the text we know");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(changed(e, &p));
    }
}
