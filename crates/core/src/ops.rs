use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.to_string())
}

fn check_name(name: &str) -> io::Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(invalid("invalid file name"));
    }
    Ok(())
}

pub fn create_note(dir: &Path, stem: &str, ext: &str, contents: &str) -> io::Result<PathBuf> {
    check_name(stem)?;
    for _ in 0..1000 {
        let p = crate::textio::unique_path(dir, stem, ext);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
        {
            Ok(mut f) => {
                f.write_all(contents.as_bytes())?;
                return Ok(p);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not find a free file name",
    ))
}

pub fn create_dir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    check_name(name)?;
    let p = parent.join(name);
    std::fs::create_dir(&p)?;
    Ok(p)
}

fn same_entry(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::symlink_metadata(a), std::fs::symlink_metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        true
    }
}

pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    if from == to {
        return Ok(());
    }
    if std::fs::symlink_metadata(to).is_ok() {
        let lc = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
        let case_only = from.parent() == to.parent() && lc(from) == lc(to) && same_entry(from, to);
        if !case_only {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination exists",
            ));
        }
    }
    std::fs::rename(from, to)
}

pub fn trash(path: &Path) -> io::Result<()> {
    trash::delete(path).map_err(io::Error::other)
}

#[cfg(any(
    windows,
    all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))
))]
pub fn restore_from_trash(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "a file with this name exists",
        ));
    }
    let item = trash::os_limited::list()
        .map_err(io::Error::other)?
        .into_iter()
        .filter(|i| i.original_path() == path)
        .max_by_key(|i| i.time_deleted)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not in the trash"))?;
    trash::os_limited::restore_all([item]).map_err(io::Error::other)
}

#[cfg(not(any(
    windows,
    all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))
)))]
pub fn restore_from_trash(_: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "restoring from the trash is not supported on this system",
    ))
}

fn numbered(name: &str, is_dir: bool, n: u32) -> String {
    if n < 2 {
        return name.to_string();
    }
    let p = Path::new(name);
    match (is_dir, p.file_stem(), p.extension()) {
        (false, Some(stem), Some(ext)) => {
            format!("{} ({n}).{}", stem.to_string_lossy(), ext.to_string_lossy())
        }
        _ => format!("{name} ({n})"),
    }
}

fn copy_file(from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
    let mut src = std::fs::File::open(from)?;
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    let res = (|| {
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = io::Read::read(&mut src, &mut buf)?;
            if n == 0 {
                return dst.flush();
            }
            dst.write_all(&buf[..n])?;
            progress(n as u64);
        }
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(to);
    }
    res
}

fn same_place(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        same_entry(a, b)
    }
    #[cfg(not(unix))]
    {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }
}

fn copy_tree(from: &Path, to: &Path, top: &Path, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let ft = e.file_type()?;
        let md = if ft.is_symlink() {
            match std::fs::metadata(&src) {
                Ok(m) if m.is_file() => m,
                _ => continue,
            }
        } else {
            e.metadata()?
        };
        if md.is_dir() {
            if same_place(&src, top) {
                continue;
            }
            std::fs::create_dir(&dst)?;
            copy_tree(&src, &dst, top, progress)?;
        } else if md.is_file() {
            copy_file(&src, &dst, progress)?;
        }
    }
    Ok(())
}

pub fn copy_size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .map(|rd| rd.flatten().map(|e| copy_size(&e.path())).sum())
            .unwrap_or(0),
        Ok(_) => std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        Err(_) => 0,
    }
}

pub fn copy_into(from: &Path, dir: &Path, progress: &mut dyn FnMut(u64)) -> io::Result<PathBuf> {
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| invalid("invalid file name"))?;
    let md = std::fs::metadata(from)?;
    let is_dir = md.is_dir();
    if !is_dir && !md.is_file() {
        return Err(invalid("not a regular file or folder"));
    }
    if is_dir && dir.starts_with(from) {
        return Err(invalid("cannot copy a folder into itself"));
    }
    for n in 1..10_000 {
        let to = dir.join(numbered(&name, is_dir, n));
        let res = if is_dir {
            match std::fs::create_dir(&to) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => Err(e),
                Ok(()) => copy_tree(from, &to, &to, progress).inspect_err(|_| {
                    let _ = std::fs::remove_dir_all(&to);
                }),
            }
        } else {
            match copy_file(from, &to, progress) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                r => r,
            }
        };
        return res.map(|()| to);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not find a free file name",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_rename() {
        let t = tempfile::tempdir().unwrap();
        let a = create_note(t.path(), "Untitled", "md", "hi").unwrap();
        let b = create_note(t.path(), "Untitled", "md", "").unwrap();
        assert_eq!(a.file_name().unwrap(), "Untitled.md");
        assert_eq!(b.file_name().unwrap(), "Untitled 1.md");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "hi");
        assert!(create_note(t.path(), "a/b", "md", "").is_err());
        let d = create_dir(t.path(), "sub").unwrap();
        assert!(create_dir(t.path(), "sub").is_err());
        assert!(create_dir(t.path(), "..").is_err());
        assert!(rename(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "hi");
        let moved = d.join("m.md");
        rename(&a, &moved).unwrap();
        assert!(moved.exists() && !a.exists());
        assert!(rename(&t.path().join("none"), &t.path().join("x")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rename_never_replaces_another_file() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (
            create_dir(t.path(), "A").unwrap(),
            create_dir(t.path(), "a").unwrap(),
        );
        std::fs::write(a.join("x.md"), "upper").unwrap();
        std::fs::write(b.join("x.md"), "lower").unwrap();
        assert!(rename(&a.join("x.md"), &b.join("x.md")).is_err());
        std::fs::write(a.join("Y.md"), "1").unwrap();
        std::fs::write(a.join("y.md"), "2").unwrap();
        assert!(rename(&a.join("Y.md"), &a.join("y.md")).is_err());
        assert_eq!(std::fs::read_to_string(a.join("y.md")).unwrap(), "2");
        rename(&a.join("y.md"), &a.join("y.md")).unwrap();
        assert!(a.join("y.md").exists());
    }

    #[test]
    fn copy_into_numbers_names_and_copies_folders() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst) = (
            create_dir(t.path(), "src").unwrap(),
            create_dir(t.path(), "dst").unwrap(),
        );
        let f = src.join("note.md");
        std::fs::write(&f, "hello").unwrap();
        let mut bytes = 0;
        let a = copy_into(&f, &dst, &mut |n| bytes += n).unwrap();
        let b = copy_into(&f, &dst, &mut |_| {}).unwrap();
        let c = copy_into(&f, &dst, &mut |_| {}).unwrap();
        assert_eq!(a, dst.join("note.md"));
        assert_eq!(b, dst.join("note (2).md"));
        assert_eq!(c, dst.join("note (3).md"));
        assert_eq!(bytes, 5);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "hello");
        assert!(f.exists());
        std::fs::create_dir(src.join("sub")).unwrap();
        std::fs::write(src.join("sub").join("x.md"), "x").unwrap();
        assert_eq!(copy_size(&src), 6);
        let d1 = copy_into(&src, &dst, &mut |_| {}).unwrap();
        let d2 = copy_into(&src, &dst, &mut |_| {}).unwrap();
        assert_eq!(d1, dst.join("src"));
        assert_eq!(d2, dst.join("src (2)"));
        assert_eq!(
            std::fs::read_to_string(d2.join("sub").join("x.md")).unwrap(),
            "x"
        );
        assert!(copy_into(&src, &src.join("sub"), &mut |_| {}).is_err());
        assert!(!src.join("sub").join("src").exists());
        assert!(copy_into(&t.path().join("missing"), &dst, &mut |_| {}).is_err());
        let d3 = copy_into(&src, &src, &mut |_| {});
        assert!(d3.is_err(), "a folder is never copied into itself");
    }

    #[cfg(unix)]
    #[test]
    fn copy_into_skips_broken_links_and_fifos() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst) = (
            create_dir(t.path(), "src").unwrap(),
            create_dir(t.path(), "dst").unwrap(),
        );
        std::fs::write(src.join("a.md"), "a").unwrap();
        std::os::unix::fs::symlink(t.path().join("none"), src.join("dead")).unwrap();
        std::os::unix::fs::symlink(&src, src.join("loop")).unwrap();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(src.join("pipe"))
                .status()
                .unwrap()
                .success()
        );
        let d = copy_into(&src, &dst, &mut |_| {}).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["a.md"]);
    }
}
