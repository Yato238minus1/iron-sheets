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
    pub text: String,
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

impl Expect {
    fn changed(self, path: &Path) -> bool {
        let missing = |e: &io::Error| e.kind() == io::ErrorKind::NotFound;
        match std::fs::metadata(path).and_then(|m| m.modified()) {
            Err(e) => !missing(&e),
            Ok(now) if self.unreadable == Some(now) => false,
            Ok(_) => {
                let most = (self.len as u64).saturating_mul(2).saturating_add(3);
                match textio::load_text_capped(path, most).map_err(io::Error::from) {
                    Ok(l) => l.text.len() != self.len || hash_text(&l.text) != self.hash,
                    Err(e) => !missing(&e),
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

fn write(job: &SaveJob, conflict: &Cell<bool>) -> io::Result<Option<SystemTime>> {
    let check = |file: &Path| {
        conflict.set(job.expect.is_some_and(|e| e.changed(file)));
        if conflict.get() {
            return Err(io::Error::other(crate::i18n::tr(
                "the file was changed by another program",
            )));
        }
        Ok(())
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
    let bytes = textio::encode_text(&job.text, job.ending, job.bom);
    textio::write_checked(&job.path, &bytes, check)
}

pub(crate) fn run(job: SaveJob) -> SaveDone {
    let conflict = Cell::new(false);
    let result = match &job.locks {
        Some(dir) => {
            let file = textio::follow_links(&job.path).unwrap_or_else(|_| job.path.clone());
            locked(&save_lock(dir, &file), || write(&job, &conflict))
        }
        None => write(&job, &conflict),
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
    Checked(PathBuf, io::Result<SystemTime>, bool),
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
                                let changed = expect.is_none_or(|e| e.changed(&p));
                                Done::Checked(p, m, changed)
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
            assert!(!expect(text).changed(&p), "{text:?}");
        }
        std::fs::write(&p, "a\0b").unwrap();
        assert!(expect("abc").changed(&p));
        let file = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        file.set_len(crate::docs::MAX_TEXT_BYTES + 1).unwrap();
        assert!(expect("abc").changed(&p));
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
        assert!(!e.changed(&p));
        std::fs::write(&p, "mine").unwrap();
        assert!(!e.changed(&p), "the text we know");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(e.changed(&p));
    }
}
