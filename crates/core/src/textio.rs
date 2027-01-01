use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

const BINARY_SNIFF_BYTES: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
}

#[derive(Debug, Clone)]
pub struct LoadedText {
    pub text: String,
    pub line_ending: LineEnding,
    pub bom: bool,
    pub lossy: bool,
    pub mtime: Option<SystemTime>,
}

#[derive(Debug)]
pub enum BoundedLoadError {
    Io(io::Error),
    TooLarge { size: u64, limit: u64 },
    Binary,
}

impl fmt::Display for BoundedLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::TooLarge { .. } => f.write_str("file is too large to open"),
            Self::Binary => f.write_str("binary file, not opened"),
        }
    }
}

impl std::error::Error for BoundedLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::TooLarge { .. } | Self::Binary => None,
        }
    }
}

impl From<io::Error> for BoundedLoadError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<BoundedLoadError> for io::Error {
    fn from(e: BoundedLoadError) -> Self {
        match e {
            BoundedLoadError::Io(err) => err,
            BoundedLoadError::TooLarge { .. } => io::Error::other("file is too large to open"),
            BoundedLoadError::Binary => io::Error::other("binary file, not opened"),
        }
    }
}

fn initial_capacity(len: u64) -> usize {
    if len == 0 {
        0
    } else {
        usize::try_from(len.saturating_add(1)).unwrap_or(usize::MAX)
    }
}

pub fn load_text(path: &Path) -> io::Result<LoadedText> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let mtime = meta.modified().ok();
    let mut bytes = Vec::with_capacity(initial_capacity(meta.len()));
    file.read_to_end(&mut bytes)?;
    Ok(decode(bytes, mtime))
}

pub fn load_text_bounded(path: &Path, max_bytes: u64) -> Result<LoadedText, BoundedLoadError> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    load_text_from_file_bounded(file, &meta, max_bytes)
}

pub fn load_text_capped(path: &Path, max_bytes: u64) -> Result<LoadedText, BoundedLoadError> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    let bytes = read_capped(file, &meta, max_bytes)?;
    Ok(decode(bytes, meta.modified().ok()))
}

pub fn load_text_from_file_bounded(
    file: File,
    meta: &std::fs::Metadata,
    max_bytes: u64,
) -> Result<LoadedText, BoundedLoadError> {
    let buf = read_capped(file, meta, max_bytes)?;
    if memchr::memchr(0, &buf[..buf.len().min(BINARY_SNIFF_BYTES)]).is_some() {
        return Err(BoundedLoadError::Binary);
    }
    Ok(decode(buf, meta.modified().ok()))
}

fn read_capped(
    file: File,
    meta: &std::fs::Metadata,
    max_bytes: u64,
) -> Result<Vec<u8>, BoundedLoadError> {
    if meta.is_dir() {
        return Err(BoundedLoadError::Io(io::Error::from(
            io::ErrorKind::IsADirectory,
        )));
    }
    let len = meta.len();
    if len > max_bytes {
        return Err(BoundedLoadError::TooLarge {
            size: len,
            limit: max_bytes,
        });
    }
    let mut buf = Vec::with_capacity(initial_capacity(len));
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(BoundedLoadError::TooLarge {
            size: buf.len() as u64,
            limit: max_bytes,
        });
    }
    Ok(buf)
}

pub(crate) fn decode(mut bytes: Vec<u8>, mtime: Option<SystemTime>) -> LoadedText {
    let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    if bom {
        bytes.drain(..3);
    }
    let (mut text, lossy) = match String::from_utf8(bytes) {
        Ok(s) => (s, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    };
    let line_ending = most_lines_end(text.as_bytes());
    if memchr::memmem::find(text.as_bytes(), b"\r\n").is_some() {
        text = text.replace("\r\n", "\n");
    }
    LoadedText {
        text,
        line_ending,
        bom,
        lossy,
        mtime,
    }
}

pub fn decode_text_lf(bytes: Vec<u8>) -> Option<String> {
    if memchr::memchr(0, &bytes[..bytes.len().min(BINARY_SNIFF_BYTES)]).is_some() {
        return None;
    }
    Some(decode(bytes, None).text)
}

fn most_lines_end(bytes: &[u8]) -> LineEnding {
    let crlf = memchr::memmem::find_iter(bytes, b"\r\n").count();
    if crlf > 0 && 2 * crlf >= memchr::memchr_iter(b'\n', bytes).count() {
        LineEnding::Crlf
    } else {
        LineEnding::Lf
    }
}

pub fn detect_style(bytes: &[u8]) -> (LineEnding, bool) {
    (
        most_lines_end(bytes),
        bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
    )
}

pub fn encode_text(text: &str, ending: LineEnding, bom: bool) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(text.len() + text.len() / 32 + 3);
    if bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    match ending {
        LineEnding::Lf => out.extend_from_slice(text.as_bytes()),
        LineEnding::Crlf => {
            let b = text.as_bytes();
            let mut last = 0;
            for i in memchr::memchr_iter(b'\n', b) {
                out.extend_from_slice(&b[last..i]);
                if !(i > 0 && b[i - 1] == b'\r') {
                    out.push(b'\r');
                }
                out.push(b'\n');
                last = i + 1;
            }
            out.extend_from_slice(&b[last..]);
        }
    }
    out
}

pub fn save_text(
    path: &Path,
    text: &str,
    ending: LineEnding,
    bom: bool,
) -> io::Result<Option<SystemTime>> {
    write_checked(path, &encode_text(text, ending, bom), |_| Ok(()))
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

const MAX_LINKS: usize = 64;

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_checked(path, bytes, |_| Ok(())).map(drop)
}

pub fn atomic_write_unflushed(path: &Path, bytes: &[u8]) -> io::Result<()> {
    swap_in(path, bytes, |_| Ok(()), |_| Ok(())).map(drop)
}

pub fn write_checked(
    path: &Path,
    bytes: &[u8],
    check: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<Option<SystemTime>> {
    swap_in(path, bytes, check, File::sync_all)
}

pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    create(path, bytes, File::sync_all).map(drop)
}

pub fn follow_links(path: &Path) -> io::Result<PathBuf> {
    let mut at = path.to_path_buf();
    for _ in 0..MAX_LINKS {
        let Ok(to) = std::fs::read_link(&at) else {
            return Ok(at);
        };
        at = at.parent().unwrap_or(Path::new("")).join(to);
    }
    Err(io::Error::other("too many symbolic links"))
}

pub(crate) fn cannot_flush(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    ) || (cfg!(windows) && matches!(e.raw_os_error(), Some(1 | 50)))
}

fn create(
    path: &Path,
    bytes: &[u8],
    sync: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<Option<SystemTime>> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let res = f.write_all(bytes).and_then(|()| match sync(&f) {
        Err(e) if !cannot_flush(&e) => Err(e),
        _ => Ok(f.metadata().and_then(|m| m.modified()).ok()),
    });
    drop(f);
    if res.is_err() {
        let _ = std::fs::remove_file(path);
    }
    res
}

fn swap_in(
    path: &Path,
    bytes: &[u8],
    check: impl FnOnce(&Path) -> io::Result<()>,
    sync: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<Option<SystemTime>> {
    let path = &follow_links(path)?;
    let old = std::fs::metadata(path).ok();
    if old.as_ref().is_some_and(|m| !m.is_file()) {
        return Err(io::Error::other("not a regular file"));
    }
    let old = old.map(|m| m.permissions());
    #[cfg(windows)]
    let existed = old.is_some();
    if old.as_ref().is_some_and(std::fs::Permissions::readonly) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "read-only file",
        ));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name: String = name.chars().take(40).collect();
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let mtime = create(&tmp, bytes, sync)?;
    if let Some(p) = old {
        let _ = std::fs::set_permissions(&tmp, p);
    }
    #[cfg(windows)]
    let mtime = if existed && crate::carry::carry_over(path, &tmp) {
        std::fs::metadata(&tmp).and_then(|m| m.modified()).ok()
    } else {
        mtime
    };
    check(path)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
    Ok(mtime)
}

pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let ext = ext.trim_start_matches('.');
    let make = |n: u32| {
        let mut name = String::from(stem);
        if n > 0 {
            name.push(' ');
            name.push_str(&n.to_string());
        }
        if !ext.is_empty() {
            name.push('.');
            name.push_str(ext);
        }
        dir.join(name)
    };
    let mut n = 0;
    loop {
        let p = make(n);
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_odd_line_does_not_change_the_line_ends_of_all_others() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        for (disk, ending, saved) in [
            ("a\nb\r\nc\nd\n", LineEnding::Lf, "a\nb\nc\nd\n"),
            (
                "a\r\nb\nc\r\nd\r\n",
                LineEnding::Crlf,
                "a\r\nb\r\nc\r\nd\r\n",
            ),
        ] {
            std::fs::write(&p, disk).unwrap();
            let l = load_text(&p).unwrap();
            assert_eq!((&*l.text, l.line_ending), ("a\nb\nc\nd\n", ending));
            assert_eq!(detect_style(disk.as_bytes()).0, ending);
            save_text(&p, &l.text, l.line_ending, l.bom).unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), saved.as_bytes());
        }
    }

    #[test]
    fn crlf_bom_roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, b"\xEF\xBB\xBFone\r\ntwo\r\n\r\nthree").unwrap();
        let l = load_text(&p).unwrap();
        assert_eq!(l.text, "one\ntwo\n\nthree");
        assert_eq!(l.line_ending, LineEnding::Crlf);
        assert!(l.bom && !l.lossy && l.mtime.is_some());
        save_text(&p, &l.text, l.line_ending, l.bom).unwrap();
        assert_eq!(
            std::fs::read(&p).unwrap(),
            b"\xEF\xBB\xBFone\r\ntwo\r\n\r\nthree"
        );
    }

    #[test]
    fn lf_and_lossy() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, b"a\nb\xFF\n").unwrap();
        let l = load_text(&p).unwrap();
        assert_eq!(l.line_ending, LineEnding::Lf);
        assert!(l.lossy && !l.bom);
        assert_eq!(l.text, "a\nb\u{FFFD}\n");
        assert!(load_text(&t.path().join("missing")).is_err());
    }

    #[test]
    fn atomic_save_over_existing() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "old").unwrap();
        let m = save_text(&p, "new\ntext", LineEnding::Lf, false).unwrap();
        assert!(m.is_some());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "new\ntext");
        let names: Vec<_> = std::fs::read_dir(t.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "no temp files left: {names:?}");
    }

    #[test]
    fn a_check_that_fails_right_before_the_swap_keeps_the_file() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "old").unwrap();
        let r = write_checked(&p, b"mine", |_| {
            std::fs::write(&p, "theirs").unwrap();
            Err(io::Error::other("changed"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "theirs");
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
        let m = write_checked(&p, b"mine", |_| Ok(())).unwrap();
        assert_eq!(m, std::fs::metadata(&p).unwrap().modified().ok());
    }

    #[test]
    fn a_write_without_a_flush_still_swaps_the_whole_file_in() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("page.svg");
        std::fs::write(&p, "old").unwrap();
        let mut old = File::open(&p).unwrap();
        atomic_write_unflushed(&p, b"new").unwrap();
        let mut kept = String::new();
        std::io::Read::read_to_string(&mut old, &mut kept).unwrap();
        if cfg!(unix) {
            assert_eq!(kept, "old", "replaced by a rename");
        }
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "new");
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_save_keeps_the_hidden_attribute() {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        let mut hidden = std::fs::OpenOptions::new();
        drop(hidden.write(true).create_new(true).attributes(2).open(&p));
        assert_ne!(std::fs::metadata(&p).unwrap().file_attributes() & 2, 0);
        atomic_write(&p, b"new").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
        assert_ne!(std::fs::metadata(&p).unwrap().file_attributes() & 2, 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_save_over_a_locked_file_fails_cleanly_and_works_after() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "old").unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&p)
            .unwrap();
        assert!(atomic_write(&p, b"new").is_err());
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1, "no temp");
        drop(lock);
        assert_eq!(std::fs::read(&p).unwrap(), b"old");
        atomic_write(&p, b"new").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
    }

    #[cfg(windows)]
    #[test]
    fn paths_over_260_characters_create_save_and_rename() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("d".repeat(120)).join("e".repeat(120));
        std::fs::create_dir_all(&dir).unwrap();
        let p = crate::ops::create_note(&dir, &"n".repeat(60), "md", "a").unwrap();
        assert!(p.as_os_str().len() > 300);
        atomic_write(&p, b"b").unwrap();
        let to = dir.join(format!("{}.md", "m".repeat(60)));
        crate::ops::rename(&p, &to).unwrap();
        assert_eq!(load_text(&to).unwrap().text, "b");
    }

    #[cfg(unix)]
    #[test]
    fn a_save_goes_through_links_to_the_real_file() {
        use std::os::unix::fs::symlink;
        let t = tempfile::tempdir().unwrap();
        let (notes, shared) = (t.path().join("notes"), t.path().join("shared"));
        std::fs::create_dir(&notes).unwrap();
        std::fs::create_dir(&shared).unwrap();
        std::fs::write(shared.join("todo.md"), "old").unwrap();
        symlink("../shared/todo.md", notes.join("link.md")).unwrap();
        symlink(notes.join("link.md"), notes.join("chain.md")).unwrap();
        symlink("../shared/new.md", notes.join("dangling.md")).unwrap();
        for (link, real) in [
            ("link.md", "todo.md"),
            ("chain.md", "todo.md"),
            ("dangling.md", "new.md"),
        ] {
            let p = notes.join(link);
            let m = write_checked(&p, link.as_bytes(), |real_file| {
                assert!(!real_file.is_symlink() && real_file.ends_with(real));
                Ok(())
            })
            .unwrap();
            assert!(std::fs::symlink_metadata(&p).unwrap().is_symlink());
            assert_eq!(std::fs::read_to_string(shared.join(real)).unwrap(), link);
            assert_eq!(m, std::fs::metadata(&p).unwrap().modified().ok());
        }
        let count = |d: &Path| std::fs::read_dir(d).unwrap().count();
        assert_eq!((count(&notes), count(&shared)), (3, 2), "no temp files");
        symlink("b.md", notes.join("a.md")).unwrap();
        symlink("a.md", notes.join("b.md")).unwrap();
        assert!(save_text(&notes.join("a.md"), "x", LineEnding::Lf, false).is_err());
        assert!(
            ["a.md", "b.md"]
                .iter()
                .all(|n| notes.join(n).symlink_metadata().unwrap().is_symlink()),
            "a loop is refused, not replaced"
        );
    }

    #[test]
    fn a_read_only_file_is_refused_and_kept() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "old").unwrap();
        let mut only = std::fs::metadata(&p).unwrap().permissions();
        only.set_readonly(true);
        std::fs::set_permissions(&p, only).unwrap();
        let e = save_text(&p, "new", LineEnding::Lf, false).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "old");
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_flush_keeps_the_old_file_unless_the_file_system_cannot_flush() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        let save = |e: io::Error| {
            std::fs::write(&p, "old").unwrap();
            let r = swap_in(&p, b"new", |_| Ok(()), |_| Err(e));
            assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
            (r.is_ok(), std::fs::read_to_string(&p).unwrap())
        };
        assert_eq!(
            save(io::ErrorKind::StorageFull.into()),
            (false, "old".into())
        );
        assert_eq!(
            save(io::ErrorKind::Unsupported.into()),
            (true, "new".into())
        );
        #[cfg(target_os = "linux")]
        for (code, ok) in [
            (5, false),
            (28, false),
            (122, false),
            (22, true),
            (38, true),
            (95, true),
        ] {
            let text = if ok { "new" } else { "old" };
            let e = io::Error::from_raw_os_error(code);
            assert_eq!(save(e), (ok, text.into()), "os error {code}");
        }
        let copy = t.path().join("copy.md");
        let full = |_: &File| Err(io::ErrorKind::StorageFull.into());
        assert!(create(&copy, b"half", full).is_err());
        assert!(!copy.exists(), "nothing is left behind");
        write_new(&copy, b"whole").unwrap();
        assert!(write_new(&copy, b"other").is_err());
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "whole");
    }

    #[test]
    fn a_name_near_the_length_limit_saves() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join(format!("{}.md", "ä".repeat(125)));
        std::fs::write(&p, "old").unwrap();
        save_text(&p, "new", LineEnding::Lf, false).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "new");
    }

    #[test]
    fn unique_names() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(
            unique_path(t.path(), "Untitled", "md"),
            t.path().join("Untitled.md")
        );
        std::fs::write(t.path().join("Untitled.md"), "").unwrap();
        assert_eq!(
            unique_path(t.path(), "Untitled", "md"),
            t.path().join("Untitled 1.md")
        );
        std::fs::write(t.path().join("Untitled 1.md"), "").unwrap();
        assert_eq!(
            unique_path(t.path(), "Untitled", ".md"),
            t.path().join("Untitled 2.md")
        );
    }

    #[test]
    fn bounded_loads_utf8_bom_crlf_and_lossy() {
        let t = tempfile::tempdir().unwrap();

        let p_utf8 = t.path().join("utf8.md");
        std::fs::write(&p_utf8, "hello wörld\n").unwrap();
        let l = load_text_bounded(&p_utf8, 1024).unwrap();
        assert_eq!(l.text, "hello wörld\n");
        assert_eq!(l.line_ending, LineEnding::Lf);
        assert!(!l.bom && !l.lossy && l.mtime.is_some());

        let p_bom = t.path().join("bom.md");
        std::fs::write(&p_bom, b"\xEF\xBB\xBFone\r\ntwo\r\n").unwrap();
        let l = load_text_bounded(&p_bom, 1024).unwrap();
        assert_eq!(l.text, "one\ntwo\n");
        assert_eq!(l.line_ending, LineEnding::Crlf);
        assert!(l.bom && !l.lossy);

        let p_lossy = t.path().join("lossy.md");
        std::fs::write(&p_lossy, b"a\nb\xFF\n").unwrap();
        let l = load_text_bounded(&p_lossy, 1024).unwrap();
        assert_eq!(l.text, "a\nb\u{FFFD}\n");
        assert!(l.lossy && !l.bom);
        assert_eq!(l.text, load_text(&p_lossy).unwrap().text);

        let p_empty = t.path().join("empty.md");
        std::fs::write(&p_empty, b"").unwrap();
        let l = load_text_bounded(&p_empty, 0).unwrap();
        assert_eq!(l.text, "");
        assert!(!l.bom && !l.lossy);
    }

    #[test]
    fn bounded_binary_sniff_and_nul_past_8kb() {
        let t = tempfile::tempdir().unwrap();

        let p_bin0 = t.path().join("bin0.md");
        std::fs::write(&p_bin0, b"\0abc").unwrap();
        let err = load_text_bounded(&p_bin0, 1024).unwrap_err();
        assert!(matches!(err, BoundedLoadError::Binary));
        assert_eq!(io::Error::from(err).to_string(), "binary file, not opened");

        let p_bin_edge = t.path().join("bin_edge.md");
        let mut edge = vec![b'a'; BINARY_SNIFF_BYTES - 1];
        edge.push(0);
        std::fs::write(&p_bin_edge, &edge).unwrap();
        assert!(matches!(
            load_text_bounded(&p_bin_edge, 64 * 1024),
            Err(BoundedLoadError::Binary)
        ));

        let p_past_valid = t.path().join("past_valid.md");
        let mut valid = vec![b'a'; BINARY_SNIFF_BYTES];
        valid.extend_from_slice(b"\0tail");
        std::fs::write(&p_past_valid, &valid).unwrap();
        let bounded = load_text_bounded(&p_past_valid, 64 * 1024).unwrap();
        let plain = load_text(&p_past_valid).unwrap();
        assert!(!bounded.lossy);
        assert_eq!(bounded.text, plain.text);

        let p_past_lossy = t.path().join("past_lossy.md");
        let mut invalid = vec![b'a'; BINARY_SNIFF_BYTES];
        invalid.extend_from_slice(b"\0\xFFtail");
        std::fs::write(&p_past_lossy, &invalid).unwrap();
        let bounded = load_text_bounded(&p_past_lossy, 64 * 1024).unwrap();
        let plain = load_text(&p_past_lossy).unwrap();
        assert!(bounded.lossy);
        assert_eq!(bounded.text, plain.text);
    }

    #[test]
    fn bounded_oversized_missing_and_directory() {
        let t = tempfile::tempdir().unwrap();

        let p_exact = t.path().join("exact.md");
        std::fs::write(&p_exact, "0123456789abcdef").unwrap();
        assert_eq!(
            load_text_bounded(&p_exact, 16).unwrap().text,
            "0123456789abcdef"
        );

        let p_big = t.path().join("big.md");
        std::fs::write(&p_big, "0123456789abcdefg").unwrap();
        let err = load_text_bounded(&p_big, 16).unwrap_err();
        assert!(matches!(
            err,
            BoundedLoadError::TooLarge {
                size: 17,
                limit: 16
            }
        ));
        assert_eq!(
            io::Error::from(err).to_string(),
            "file is too large to open"
        );

        let err = load_text_bounded(&t.path().join("missing.md"), 1024).unwrap_err();
        assert!(matches!(err, BoundedLoadError::Io(ref e) if e.kind() == io::ErrorKind::NotFound));

        let dir = t.path().join("sub");
        std::fs::create_dir(&dir).unwrap();
        let err = load_text_bounded(&dir, 0).unwrap_err();
        assert!(matches!(err, BoundedLoadError::Io(_)));
        #[cfg(unix)]
        assert!(
            matches!(err, BoundedLoadError::Io(ref e) if e.kind() == io::ErrorKind::IsADirectory)
        );
    }

    #[cfg(windows)]
    fn stream(p: &Path, name: &str) -> PathBuf {
        let mut s = p.as_os_str().to_owned();
        s.push(":");
        s.push(name);
        PathBuf::from(s)
    }

    #[cfg(windows)]
    fn icacls(p: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("icacls")
            .arg(p)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "icacls {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[cfg(windows)]
    #[test]
    fn a_save_keeps_named_streams() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "old").unwrap();
        std::fs::write(
            stream(&p, "Zone.Identifier"),
            "[ZoneTransfer]\r\nZoneId=3\r\n",
        )
        .unwrap();
        std::fs::write(stream(&p, "second"), vec![7u8; 100_000]).unwrap();
        for save in [atomic_write, atomic_write_unflushed] {
            save(&p, b"new").unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), b"new");
            assert_eq!(
                std::fs::read_to_string(stream(&p, "Zone.Identifier")).unwrap(),
                "[ZoneTransfer]\r\nZoneId=3\r\n"
            );
            assert_eq!(
                std::fs::read(stream(&p, "second")).unwrap(),
                vec![7u8; 100_000]
            );
        }
        let m = save_text(&p, "newer", LineEnding::Lf, false).unwrap();
        assert_eq!(m, std::fs::metadata(&p).unwrap().modified().ok());
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_save_keeps_streams_and_rules_of_a_hidden_file() {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        let mut hidden = std::fs::OpenOptions::new();
        drop(hidden.write(true).create_new(true).attributes(2).open(&p));
        std::fs::write(stream(&p, "mark"), "kept").unwrap();
        icacls(&p, &["/grant", "*S-1-1-0:(R)"]);
        let rules = icacls(&p, &[]);
        atomic_write(&p, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(stream(&p, "mark")).unwrap(), "kept");
        assert_eq!(icacls(&p, &[]), rules);
        assert_ne!(std::fs::metadata(&p).unwrap().file_attributes() & 2, 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_save_keeps_explicit_access_rules() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "old").unwrap();
        icacls(&p, &["/grant", "*S-1-1-0:(R)"]);
        let added = icacls(&p, &[]);
        atomic_write(&p, b"new").unwrap();
        assert_eq!(icacls(&p, &[]), added, "a rule added to the inherited ones");
        let builtin = [
            545, 546, 547, 551, 555, 556, 558, 559, 562, 568, 569, 573, 578, 580,
        ];
        let well_known = [1, 2, 3, 4, 6, 7, 9, 11, 13, 14, 15, 19, 20];
        let sids: Vec<String> = ["1-0", "2-0", "2-1"]
            .iter()
            .map(|s| format!("*S-1-{s}"))
            .chain(well_known.iter().map(|n| format!("*S-1-5-{n}")))
            .chain(builtin.iter().map(|n| format!("*S-1-5-32-{n}")))
            .collect();
        let allow: Vec<String> = sids.iter().map(|s| format!("{s}:(R)")).collect();
        let deny: Vec<String> = sids.iter().map(|s| format!("{s}:(DC)")).collect();
        let mut args = vec!["/grant"];
        args.extend(allow.iter().map(String::as_str));
        args.push("/deny");
        args.extend(deny.iter().map(String::as_str));
        icacls(&p, &args);
        let long = icacls(&p, &[]);
        atomic_write(&p, b"new").unwrap();
        assert_eq!(
            icacls(&p, &[]),
            long,
            "more rules than the first buffer holds"
        );
        icacls(&p, &["/inheritance:d"]);
        let own = icacls(&p, &[]);
        assert_ne!(own, added);
        atomic_write(&p, b"newer").unwrap();
        assert_eq!(icacls(&p, &[]), own, "inheritance switched off");
        assert_eq!(std::fs::read(&p).unwrap(), b"newer");
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_save_keeps_streams_rules_and_attributes_of_a_path_over_260_characters() {
        use std::os::windows::fs::MetadataExt;
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("d".repeat(120)).join("e".repeat(120));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(format!("{}.md", "n".repeat(60)));
        std::fs::write(&p, "old").unwrap();
        std::fs::write(stream(&p, "mark"), "kept").unwrap();
        atomic_write(&p, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(stream(&p, "mark")).unwrap(), "kept");
        assert_eq!(std::fs::metadata(&p).unwrap().file_attributes() & 2, 0);
    }
}
