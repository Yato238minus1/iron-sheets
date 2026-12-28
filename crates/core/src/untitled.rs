use std::io;
use std::path::{Path, PathBuf};

const PREFIX: &str = "Untitled-";
const EXT: &str = "md";

pub fn path_for(dir: &Path, n: u32) -> PathBuf {
    dir.join(format!("{PREFIX}{n}.{EXT}"))
}

pub fn number_of(dir: &Path, path: &Path) -> Option<u32> {
    if dir.as_os_str().is_empty() || path.parent()? != dir {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let n = name.strip_prefix(PREFIX)?.strip_suffix(".md")?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

pub fn next_number(dir: &Path, mut taken: impl FnMut(u32) -> bool) -> u32 {
    let mut n = 1;
    let exists = |n| std::fs::symlink_metadata(path_for(dir, n)).is_ok();
    while exists(n) || taken(n) || exists(n) {
        n += 1;
    }
    n
}

pub fn remove_empty(path: &Path) -> io::Result<bool> {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
        Ok(m) if m.len() == 0 => std::fs::remove_file(path).map(|()| true),
        Ok(_) => Ok(false),
    }
}

pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "a file with that name already exists",
        ));
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let mut src = std::fs::File::open(from)?;
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    let res = io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all());
    drop(dst);
    match res {
        Ok(()) => {
            let _ = std::fs::remove_file(from);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(to);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_empty_file_is_removed() {
        let t = tempfile::tempdir().unwrap();
        let p = path_for(t.path(), 1);
        assert!(remove_empty(&p).unwrap());
        std::fs::write(&p, "x").unwrap();
        assert!(!remove_empty(&p).unwrap() && p.exists());
        std::fs::write(&p, "").unwrap();
        assert!(remove_empty(&p).unwrap() && !p.exists());
    }

    #[test]
    fn numbers_and_paths() {
        let d = Path::new("/data/untitled");
        assert_eq!(path_for(d, 3), d.join("Untitled-3.md"));
        assert_eq!(number_of(d, &d.join("Untitled-12.md")), Some(12));
        assert_eq!(number_of(d, &d.join("Untitled-.md")), None);
        assert_eq!(number_of(d, &d.join("Untitled-1x.md")), None);
        assert_eq!(number_of(d, &d.join("sub").join("Untitled-1.md")), None);
        assert_eq!(number_of(d, Path::new("/elsewhere/Untitled-1.md")), None);
        assert_eq!(number_of(Path::new(""), Path::new("Untitled-1.md")), None);
    }

    #[test]
    fn next_number_skips_taken_and_existing() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(next_number(t.path(), |_| false), 1);
        std::fs::write(path_for(t.path(), 1), "x").unwrap();
        assert_eq!(next_number(t.path(), |_| false), 2);
        assert_eq!(next_number(t.path(), |n| n == 2), 3);
    }

    #[test]
    fn move_never_overwrites() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a.md"), t.path().join("b.md"));
        std::fs::write(&a, "one").unwrap();
        std::fs::write(&b, "two").unwrap();
        assert!(move_file(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "two");
        let c = t.path().join("c.md");
        move_file(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "one");
    }
}
