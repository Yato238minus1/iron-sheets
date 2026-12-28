use crate::untitled::{number_of, path_for};
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, TryLockError};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const LOCK_WAIT: Duration = Duration::from_secs(2);
const KEPT: &str = "kept";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub enum Hold {
    Mine(Lock),
    Taken,
    Unsupported,
}

fn open(path: &Path) -> io::Result<Lock> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map(Lock)
}

pub fn hold(path: &Path) -> Hold {
    let Ok(f) = open(path) else {
        return Hold::Unsupported;
    };
    match f.0.try_lock() {
        Ok(()) => Hold::Mine(f),
        Err(TryLockError::WouldBlock) => Hold::Taken,
        Err(TryLockError::Error(_)) => Hold::Unsupported,
    }
}

fn wait_for(lock: impl Fn() -> Result<(), TryLockError>) -> bool {
    let t0 = Instant::now();
    loop {
        match lock() {
            Ok(()) => return true,
            Err(TryLockError::WouldBlock) if t0.elapsed() < LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(_) => return false,
        }
    }
}

pub fn locked<R>(path: &Path, work: impl FnOnce() -> R) -> R {
    let guard = open(path).ok();
    if let Some(f) = &guard {
        wait_for(|| f.0.try_lock());
    }
    work()
}

pub fn hold_shared(path: &Path) -> Option<Lock> {
    let f = open(path).ok()?;
    wait_for(|| f.0.try_lock_shared()).then_some(f)
}

pub fn save_lock(locks: &Path, file: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut h);
    locks.join(format!("save-{}", h.finish() % 64))
}

fn read_stamp(f: &mut File) -> Option<(u64, bool)> {
    let mut s = String::new();
    f.rewind().ok()?;
    f.take(32).read_to_string(&mut s).ok()?;
    let mut parts = s.split_whitespace();
    Some((parts.next()?.parse().ok()?, parts.next() == Some(KEPT)))
}

fn read_number(f: &mut File) -> Option<u64> {
    read_stamp(f).map(|s| s.0)
}

fn write_text(f: &mut File, text: &str) -> io::Result<()> {
    f.set_len(0)?;
    f.rewind()?;
    f.write_all(text.as_bytes())
}

fn write_number(f: &mut File, n: u64) -> io::Result<()> {
    write_text(f, &n.to_string())
}

#[derive(Default)]
pub struct Start {
    pub count: Option<u64>,
    pub first: bool,
    _app: Option<Lock>,
}

pub fn start(locks: &Path) -> Start {
    locked(&locks.join("start"), || start_alone(locks))
}

fn start_alone(locks: &Path) -> Start {
    let path = locks.join("app");
    let (mut f, first) = match hold(&path) {
        Hold::Mine(f) => (f, true),
        Hold::Taken => match open(&path) {
            Ok(f) => (f, false),
            Err(_) => return Start::default(),
        },
        Hold::Unsupported => return Start::default(),
    };
    let mut count = None;
    if first {
        let next = read_number(&mut f.0).unwrap_or(0) + 1;
        count = write_number(&mut f.0, next).is_ok().then_some(next);
        let _ = f.0.unlock();
    }
    if !wait_for(|| f.0.try_lock_shared()) {
        return Start::default();
    }
    Start {
        count: count.or_else(|| read_number(&mut f.0)),
        first,
        _app: Some(f),
    }
}

fn note_lock(locks: &Path, n: u32) -> PathBuf {
    locks.join(format!("untitled-{n}"))
}

#[derive(Default)]
pub struct Claims {
    locks: PathBuf,
    start: Option<u64>,
    held: BTreeMap<u32, Lock>,
}

impl Claims {
    pub fn new(locks: PathBuf, start: Option<u64>) -> Claims {
        Claims {
            locks,
            start,
            held: BTreeMap::new(),
        }
    }

    pub fn take(&mut self, n: u32) -> bool {
        if self.held.contains_key(&n) {
            return true;
        }
        match hold(&note_lock(&self.locks, n)) {
            Hold::Mine(mut f) => {
                self.stamp(&mut f.0);
                self.held.insert(n, f);
                true
            }
            Hold::Taken => false,
            Hold::Unsupported => true,
        }
    }

    pub fn mark_kept(&mut self, n: u32) {
        if let (Some(start), Hold::Mine(mut f)) = (self.start, hold(&note_lock(&self.locks, n))) {
            let _ = write_text(&mut f.0, &format!("{start} {KEPT}"));
        }
    }

    pub fn keep_only(&mut self, open: impl Fn(u32) -> bool) {
        let gone: Vec<u32> = self.held.keys().copied().filter(|n| !open(*n)).collect();
        for n in gone {
            if let Some(mut f) = self.held.remove(&n) {
                self.stamp(&mut f.0);
            }
        }
    }

    fn stamp(&self, f: &mut File) {
        if let Some(n) = self.start {
            let _ = write_number(f, n);
        }
    }
}

impl Drop for Claims {
    fn drop(&mut self) {
        self.keep_only(|_| false);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleNote {
    pub path: PathBuf,
    pub first_line: String,
    pub modified: SystemTime,
    pub workspace: Option<String>,
    pub lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Starts(u64),
    Days(u64),
}

pub fn idle_notes(
    untitled: &Path,
    locks: &Path,
    start: u64,
    limit: Option<Limit>,
    listed: Option<&HashMap<PathBuf, String>>,
) -> Vec<IdleNote> {
    let mut numbers: Vec<u32> = std::fs::read_dir(untitled)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| number_of(untitled, &e.path()))
                .collect()
        })
        .unwrap_or_default();
    numbers.sort_unstable();
    let now = SystemTime::now();
    numbers
        .into_iter()
        .filter_map(|n| {
            let Hold::Mine(mut lock) = hold(&note_lock(locks, n)) else {
                return None;
            };
            let path = path_for(untitled, n);
            let meta = std::fs::metadata(&path)
                .ok()
                .filter(std::fs::Metadata::is_file)?;
            let modified = meta.modified().ok()?;
            let seen = lock.0.metadata().and_then(|m| m.modified()).ok()?;
            let stamp = read_stamp(&mut lock.0).filter(|_| modified <= seen);
            let workspace = listed.and_then(|l| l.get(&path)).cloned();
            let lost = listed.is_some() && workspace.is_none() && !stamp.is_some_and(|s| s.1);
            if !lost {
                let Some((last, _)) = stamp else {
                    let _ = write_number(&mut lock.0, start);
                    return None;
                };
                let due = match limit? {
                    Limit::Starts(max) => start.saturating_sub(last) >= max,
                    Limit::Days(max) => now
                        .duration_since(seen)
                        .is_ok_and(|age| age.as_secs() / DAY.as_secs() >= max),
                };
                if !due {
                    return None;
                }
            }
            if meta.len() == 0 {
                let _ = crate::untitled::remove_empty(&path);
                return None;
            }
            Some(IdleNote {
                workspace,
                lost,
                first_line: first_line(&path)?,
                path,
                modified,
            })
        })
        .collect()
}

pub fn first_line(path: &Path) -> Option<String> {
    let mut head = Vec::new();
    File::open(path)
        .ok()?
        .take(4096)
        .read_to_end(&mut head)
        .ok()?;
    let head = String::from_utf8_lossy(&head);
    let line = head.lines().map(str::trim).find(|l| !l.is_empty());
    Some(line.unwrap_or_default().chars().take(60).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(p: &Path) -> bool {
        matches!(hold(p), Hold::Mine(_))
    }

    #[test]
    fn a_lock_is_free_again_when_its_holder_goes() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("locks").join("ws-a");
        let Hold::Mine(first) = hold(&p) else {
            panic!("free lock")
        };
        assert!(matches!(hold(&p), Hold::Taken));
        drop(first);
        assert!(mine(&p));
        let file = t.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(matches!(hold(&file.join("x")), Hold::Unsupported));
    }

    #[test]
    fn a_child_process_that_is_just_starting_does_not_keep_a_lock() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("ws-a");
        let Hold::Mine(first) = hold(&p) else {
            panic!("free lock")
        };
        let in_the_child = first.0.try_clone().unwrap();
        drop(first);
        assert!(mine(&p), "exclusive");
        let shared = hold_shared(&p).unwrap();
        let also_in_the_child = shared.0.try_clone().unwrap();
        drop(shared);
        assert!(mine(&p), "shared");
        drop((in_the_child, also_in_the_child));
    }

    #[test]
    fn only_the_first_running_instance_counts_a_start() {
        let t = tempfile::tempdir().unwrap();
        let a = start(t.path());
        assert_eq!((a.first, a.count), (true, Some(1)));
        let b = start(t.path());
        assert_eq!((b.first, b.count), (false, Some(1)));
        drop(a);
        let c = start(t.path());
        assert!(!c.first, "b still runs");
        drop((b, c));
        assert_eq!(start(t.path()).count, Some(2));
        std::fs::write(t.path().join("app"), "junk").unwrap();
        assert_eq!(start(t.path()).count, Some(1), "a broken count starts over");
    }

    #[test]
    fn locked_work_of_two_threads_never_overlaps() {
        let t = tempfile::tempdir().unwrap();
        let (lock, n) = (t.path().join("write"), t.path().join("n"));
        std::fs::write(&n, "0").unwrap();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..25 {
                        locked(&lock, || {
                            let v: u32 = std::fs::read_to_string(&n).unwrap().parse().unwrap();
                            std::fs::write(&n, (v + 1).to_string()).unwrap();
                        });
                    }
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&n).unwrap(), "100");
    }

    struct Notes(tempfile::TempDir);

    impl Notes {
        fn new(files: &[(u32, &str)]) -> Notes {
            let t = tempfile::tempdir().unwrap();
            std::fs::create_dir(t.path().join("u")).unwrap();
            for (n, text) in files {
                std::fs::write(path_for(&t.path().join("u"), *n), text).unwrap();
            }
            Notes(t)
        }
        fn dir(&self) -> PathBuf {
            self.0.path().join("u")
        }
        fn locks(&self) -> PathBuf {
            self.0.path().join("l")
        }
        fn due(&self, start: u64, limit: Limit) -> Vec<u32> {
            self.idle(start, limit)
                .iter()
                .filter_map(|n| number_of(&self.dir(), &n.path))
                .collect()
        }
        fn idle(&self, start: u64, limit: Limit) -> Vec<IdleNote> {
            let listed = (1..9).map(|n| (path_for(&self.dir(), n), "w".to_string()));
            let listed = listed.collect();
            idle_notes(
                &self.dir(),
                &self.locks(),
                start,
                Some(limit),
                Some(&listed),
            )
        }
    }

    #[test]
    fn a_note_is_idle_after_the_limit_and_counts_from_when_it_is_first_seen() {
        let n = Notes::new(&[(1, "\n  # Plan\nx"), (2, "")]);
        assert!(n.due(100, Limit::Starts(3)).is_empty(), "first seen now");
        assert!(n.due(102, Limit::Starts(3)).is_empty());
        assert!(path_for(&n.dir(), 2).exists());
        let got = n.idle(103, Limit::Starts(3));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].first_line, "# Plan");
        assert_eq!(
            (got[0].workspace.as_deref(), got[0].lost),
            (Some("w"), false)
        );
        assert!(!path_for(&n.dir(), 2).exists(), "an empty one just goes");
        assert!(path_for(&n.dir(), 1).exists(), "one with text is only told");
        assert!(n.due(1, Limit::Starts(3)).is_empty(), "a reset count");
    }

    #[test]
    fn opening_or_changing_a_note_starts_the_count_again_and_an_open_one_is_never_idle() {
        let n = Notes::new(&[(1, "a"), (2, "b")]);
        assert!(n.due(1, Limit::Starts(5)).is_empty());
        let mut other = Claims::new(n.locks(), Some(6));
        assert!(other.take(1));
        assert_eq!(n.due(6, Limit::Starts(5)), [2], "1 is open elsewhere");
        let mut second = Claims::new(n.locks(), Some(6));
        assert!(!second.take(1), "held by the other instance");
        drop(other);
        assert!(second.take(1));
        second.keep_only(|_| false);
        assert_eq!(n.due(10, Limit::Starts(5)), [2]);
        assert_eq!(n.due(11, Limit::Starts(5)), [1, 2]);
        let f = File::options()
            .write(true)
            .open(path_for(&n.dir(), 2))
            .unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        assert_eq!(n.due(11, Limit::Starts(5)), [1], "2 was changed outside");
    }

    #[test]
    fn a_note_in_no_session_is_told_at_once_until_it_is_kept() {
        let n = Notes::new(&[(1, "a"), (2, "")]);
        let lost = |start, limit| {
            let got = idle_notes(&n.dir(), &n.locks(), start, limit, Some(&HashMap::new()));
            got.iter().map(|i| i.lost).collect::<Vec<_>>()
        };
        assert_eq!(lost(1, None), [true]);
        assert!(!path_for(&n.dir(), 2).exists());
        assert_eq!(lost(2, None), [true], "until it is answered");
        let mut c = Claims::new(n.locks(), Some(2));
        c.mark_kept(1);
        assert!(lost(3, None).is_empty() && lost(4, Some(Limit::Starts(3))).is_empty());
        assert_eq!(
            lost(5, Some(Limit::Starts(3))),
            [false],
            "then it is unused"
        );
        assert!(c.take(1));
        drop(c);
        assert_eq!(lost(6, None), [true], "used again and lost again");
    }

    #[test]
    fn days_count_from_the_last_time_a_note_was_open() {
        let n = Notes::new(&[(1, "a")]);
        assert!(n.due(1, Limit::Days(2)).is_empty());
        let age = |days: u64| {
            let t = SystemTime::now() - DAY * days as u32;
            for p in [path_for(&n.dir(), 1), note_lock(&n.locks(), 1)] {
                let f = File::options().write(true).open(p).unwrap();
                f.set_modified(t).unwrap();
            }
        };
        age(1);
        assert!(
            n.due(500, Limit::Days(2)).is_empty(),
            "starts do not matter"
        );
        age(2);
        assert_eq!(n.due(1, Limit::Days(2)), [1]);
    }
}
