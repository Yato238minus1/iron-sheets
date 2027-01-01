use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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
                if let Err(e) = f.write_all(contents.as_bytes()) {
                    drop(f);
                    let _ = std::fs::remove_file(&p);
                    return Err(e);
                }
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
        let (Some(dir), Some(name)) = (a.parent(), a.file_name()) else {
            return a == b;
        };
        let names = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name()));
        names.is_ok_and(|names| spellings(names, name) < 2)
    }
}

#[cfg(any(test, not(unix)))]
fn spellings(names: impl Iterator<Item = std::ffi::OsString>, name: &std::ffi::OsStr) -> usize {
    let lc = |n: &std::ffi::OsStr| n.to_string_lossy().to_lowercase();
    names.filter(|n| lc(n) == lc(name)).count()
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

#[cfg(windows)]
pub mod trash_stand_in {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    struct Kept {
        dir: PathBuf,
        made: usize,
        files: Vec<(PathBuf, PathBuf)>,
    }

    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

    fn with<R>(f: impl FnOnce(&mut Kept) -> R) -> Option<R> {
        let mut kept = KEPT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.as_mut().map(f)
    }

    pub fn use_folder_instead_of_the_recycle_bin(dir: PathBuf) -> io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        *KEPT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Kept {
            dir,
            made: 0,
            files: Vec::new(),
        });
        Ok(())
    }

    pub(super) fn trash(path: &Path) -> Option<io::Result<()>> {
        with(|k| {
            let to = k.dir.join(k.made.to_string());
            std::fs::rename(path, &to)?;
            k.made += 1;
            k.files.push((path.to_path_buf(), to));
            Ok(())
        })
    }

    pub(super) fn restore_all(paths: &[PathBuf]) -> Option<Vec<io::Result<()>>> {
        with(|k| paths.iter().map(|p| restore(k, p)).collect())
    }

    fn restore(k: &mut Kept, path: &Path) -> io::Result<()> {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let i = k
            .files
            .iter()
            .rposition(|(from, _)| super::same_place(from, path))
            .ok_or(io::ErrorKind::NotFound)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::rename(&k.files[i].1, path)?;
        k.files.remove(i);
        Ok(())
    }
}

pub fn trash(path: &Path) -> io::Result<()> {
    std::fs::symlink_metadata(path)?;
    #[cfg(windows)]
    if let Some(done) = trash_stand_in::trash(path) {
        return done;
    }
    trash::delete(path).map_err(|e| match e {
        trash::Error::Unknown { description } | trash::Error::Os { description, .. } => {
            io::Error::other(description)
        }
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        trash::Error::FileSystem { source, .. } => source,
        e => io::Error::other(e),
    })
}

pub fn restore_from_trash(path: &Path) -> io::Result<()> {
    restore_all_from_trash(std::slice::from_ref(&path.to_path_buf()))
        .pop()
        .unwrap_or(Ok(()))
}

#[cfg(any(
    windows,
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
))]
pub fn restore_all_from_trash(paths: &[PathBuf]) -> Vec<io::Result<()>> {
    #[cfg(windows)]
    if let Some(done) = trash_stand_in::restore_all(paths) {
        return done;
    }
    let trashed = trash::os_limited::list();
    let place = |p: &Path| {
        let dir = p
            .parent()
            .map(|d| (d.canonicalize().ok(), d.to_path_buf()))?;
        Some((dir.0.unwrap_or(dir.1), p.file_name()?.to_os_string()))
    };
    let restore = |path: &PathBuf| {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a file with this name exists",
            ));
        }
        let trashed = trashed
            .as_ref()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let wanted = place(path);
        let item = trashed
            .iter()
            .filter(|i| {
                let from = i.original_path();
                from == *path || (from.file_name() == path.file_name() && place(&from) == wanted)
            })
            .max_by_key(|i| i.time_deleted)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not in the trash"))?;
        put_back(item)
            .map_err(|e| io::Error::new(e.kind(), format!("{e}; it is still in the trash")))
    };
    paths.iter().map(restore).collect()
}

#[cfg(windows)]
fn put_back(item: &trash::TrashItem) -> io::Result<()> {
    trash::os_limited::restore_all([item.clone()]).map_err(io::Error::other)
}

#[cfg(all(
    unix,
    not(target_os = "macos"),
    not(target_os = "ios"),
    not(target_os = "android")
))]
fn put_back(item: &trash::TrashItem) -> io::Result<()> {
    let info = Path::new(&item.id);
    let (Some(trash), Some(name)) = (info.parent().and_then(Path::parent), info.file_stem()) else {
        return Err(invalid("invalid file name"));
    };
    let file = trash.join("files").join(name);
    move_back(&file, &item.original_path(), &|a, b| std::fs::rename(a, b))?;
    if std::fs::symlink_metadata(&file).is_err() {
        let _ = std::fs::remove_file(info);
    }
    Ok(())
}

#[cfg(not(any(
    windows,
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
)))]
pub fn restore_all_from_trash(paths: &[PathBuf]) -> Vec<io::Result<()>> {
    let no = |_| {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "restoring from the trash is not supported on this system",
        ))
    };
    paths.iter().map(no).collect()
}

#[cfg(unix)]
type Rename<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;

#[cfg(unix)]
fn move_back(from: &Path, to: &Path, rename: Rename<'_>) -> io::Result<()> {
    let dirs = to.ancestors().skip(1);
    let made = dirs.clone().take_while(|d| !d.exists()).count();
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match take_name(from, to, rename) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
        r => return r,
    }
    let tmp = temp_path(to);
    copy_whole(from, &tmp)
        .and_then(|()| take_name(&tmp, to, &|a, b| std::fs::rename(a, b)))
        .inspect_err(|_| remove_whole(&tmp))?;
    if dirs.take(made + 1).all(|d| flush(d).is_ok()) {
        remove_whole(from);
    }
    Ok(())
}

#[cfg(unix)]
fn flush_dir(path: &Path) -> io::Result<()> {
    flush(path)
}

#[cfg(not(unix))]
fn flush_dir(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn flush(path: &Path) -> io::Result<()> {
    match std::fs::File::open(path)?.sync_all() {
        Err(e) if !crate::textio::cannot_flush(&e) => Err(e),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn take_name(from: &Path, to: &Path, rename: Rename<'_>) -> io::Result<()> {
    let is_dir = std::fs::symlink_metadata(from)?.is_dir();
    if is_dir {
        std::fs::create_dir(to)?;
    } else {
        std::fs::File::create_new(to)?;
    }
    rename(from, to).inspect_err(|_| {
        let _ = if is_dir {
            std::fs::remove_dir(to)
        } else {
            std::fs::remove_file(to)
        };
    })
}

fn remove_whole(path: &Path) {
    let _ = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        _ => std::fs::remove_file(path),
    };
}

fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(from)?;
    if meta.is_symlink() {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(std::fs::read_link(from)?, to);
        #[cfg(not(unix))]
        return Err(invalid("a link to another place cannot change the drive"));
    }
    if meta.is_dir() {
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_whole(&e.path(), &to.join(e.file_name()))?;
        }
        flush_dir(to)?;
    } else if meta.is_file() {
        copy_file(from, to, &mut |_| {})?;
        let copy = std::fs::File::options().write(true).open(to)?;
        match copy.sync_all() {
            Err(e) if !crate::textio::cannot_flush(&e) => return Err(e),
            _ => {}
        }
        let _ = meta.modified().and_then(|m| copy.set_modified(m));
    } else {
        return Err(invalid("not a regular file or folder"));
    }
    let _ = std::fs::set_permissions(to, meta.permissions());
    Ok(())
}

type Stamp = (PathBuf, bool, u64, Option<SystemTime>);

fn stamps(path: &Path) -> io::Result<Vec<Stamp>> {
    let mut left = vec![(path.to_path_buf(), std::fs::symlink_metadata(path)?)];
    let mut found = Vec::new();
    while let Some((p, m)) = left.pop() {
        if m.is_dir() {
            for e in std::fs::read_dir(&p)? {
                let e = e?;
                left.push((e.path(), e.metadata()?));
            }
            found.push((p, true, 0, None));
        } else {
            found.push((p, false, m.len(), m.modified().ok()));
        }
    }
    found.sort();
    Ok(found)
}

pub struct CopyForMove {
    from: PathBuf,
    to: PathBuf,
    tmp: PathBuf,
    before: Vec<Stamp>,
}

impl CopyForMove {
    pub fn new(from: &Path, to: &Path) -> io::Result<CopyForMove> {
        if to.starts_with(from) {
            return Err(invalid("cannot move a folder into itself"));
        }
        let copy = CopyForMove {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            tmp: temp_path(to),
            before: stamps(from)?,
        };
        copy_whole(from, &copy.tmp)?;
        Ok(copy)
    }

    pub fn take_place(self) -> io::Result<()> {
        if stamps(&self.from)? != self.before {
            return Err(io::Error::other("it changed while it was copied"));
        }
        rename(&self.tmp, &self.to)
    }
}

impl Drop for CopyForMove {
    fn drop(&mut self) {
        remove_whole(&self.tmp);
    }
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

pub fn occupied(to: &Path) -> Option<PathBuf> {
    std::fs::symlink_metadata(to).ok()?;
    let name = to.file_name()?;
    let names: Vec<_> = std::fs::read_dir(to.parent()?)
        .map(|rd| rd.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    Some(to.with_file_name(spelled(&names, name)))
}

fn spelled<'a>(names: &'a [std::ffi::OsString], name: &'a std::ffi::OsStr) -> &'a std::ffi::OsStr {
    if names.iter().any(|n| n == name) {
        return name;
    }
    let lc = name.to_string_lossy().to_lowercase();
    names
        .iter()
        .find(|n| n.to_string_lossy().to_lowercase() == lc)
        .map_or(name, |n| n)
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        same_place(a, b)
    }
}

pub fn free_path(to: &Path, is_dir: bool) -> PathBuf {
    free_path_but(to, is_dir, |_| false)
}

pub fn free_path_but(to: &Path, is_dir: bool, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name = to
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    (1..10_000)
        .map(|n| to.with_file_name(numbered(&name, is_dir, n)))
        .find(|p| std::fs::symlink_metadata(p).is_err() && !taken(p))
        .unwrap_or_else(|| to.to_path_buf())
}

pub fn copy_over(from: &Path, to: &Path, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
    copy_over_with(from, to, progress, &trash)
}

fn copy_over_with(
    from: &Path,
    to: &Path,
    progress: &mut dyn FnMut(u64),
    trash: &dyn Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if !std::fs::metadata(from)?.is_file() || to.is_dir() {
        return Err(invalid("only a file can replace a file"));
    }
    let tmp = temp_path(to);
    copy_file(from, &tmp, progress)?;
    let res = trash(to).and_then(|()| {
        rename(&tmp, to).map_err(|e| match restore_from_trash(to) {
            Ok(()) => e,
            Err(_) => io::Error::new(e.kind(), format!("{e}; the old file is in the trash")),
        })
    });
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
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
        let parts = |p: &Path| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                .collect::<Vec<_>>()
        };
        parts(a) == parts(b)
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
            if same_place(&src, top) || Some(&*e.file_name()) == top.file_name() {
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

pub fn links_left_out(dir: &Path, found: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => links_left_out(&e.path(), found),
            Ok(t) if t.is_symlink() && !e.path().is_file() => found.push(e.path()),
            _ => {}
        }
    }
}

pub fn copy_size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => {
            std::fs::read_dir(path).map_or(0, |rd| rd.flatten().map(|e| copy_size(&e.path())).sum())
        }
        Ok(_) => std::fs::metadata(path).map_or(0, |m| m.len()),
        Err(_) => 0,
    }
}

pub fn copy_into(from: &Path, dir: &Path, progress: &mut dyn FnMut(u64)) -> io::Result<PathBuf> {
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| invalid("invalid file name"))?;
    copy_as(from, dir, &name, progress)
}

pub fn copy_as(
    from: &Path,
    dir: &Path,
    name: &str,
    progress: &mut dyn FnMut(u64),
) -> io::Result<PathBuf> {
    check_name(name)?;
    let md = std::fs::metadata(from)?;
    let is_dir = md.is_dir();
    if !is_dir && !md.is_file() {
        return Err(invalid("not a regular file or folder"));
    }
    if is_dir && dir.starts_with(from) {
        return Err(invalid("cannot copy a folder into itself"));
    }
    let tmp = temp_path(&dir.join(name));
    if !is_dir {
        copy_file(from, &tmp, progress)?;
        return give_name(&tmp, dir, name, false).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        });
    }
    std::fs::create_dir(&tmp)?;
    copy_tree(from, &tmp, &tmp, progress)
        .and_then(|()| give_name(&tmp, dir, name, true))
        .inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&tmp);
        })
}

const LEFTOVER_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

fn temp_owner(name: &str) -> Option<u32> {
    let inner = name.strip_prefix('.')?.strip_suffix(".tmp")?;
    let inner = match inner.strip_suffix(')').and_then(|n| n.rsplit_once(" (")) {
        Some((n, k)) if k.bytes().all(|b| b.is_ascii_digit()) => n,
        _ => inner,
    };
    let (n, pid) = inner.strip_suffix(".copy")?.rsplit_once('.')?;
    pid.parse().ok().filter(|_| !n.is_empty())
}

fn touched_lately(path: &Path, now: SystemTime) -> bool {
    let Ok(m) = std::fs::symlink_metadata(path) else {
        return true;
    };
    let age = m.modified().ok().and_then(|t| now.duration_since(t).ok());
    age.is_none_or(|a| a < LEFTOVER_AGE)
        || (m.is_dir()
            && std::fs::read_dir(path).map_or(true, |rd| {
                rd.flatten().any(|e| touched_lately(&e.path(), now))
            }))
}

fn folder_clock(dir: &Path) -> io::Result<SystemTime> {
    let probe = temp_path(&dir.join("clock"));
    let time = std::fs::File::create_new(&probe)
        .and_then(|mut f| f.write_all(b"x"))
        .and_then(|()| std::fs::metadata(&probe)?.modified());
    let _ = std::fs::remove_file(&probe);
    time
}

pub fn clear_leftovers(dir: &Path) {
    let foreign = |e: &std::fs::DirEntry| {
        temp_owner(&e.file_name().to_string_lossy()).is_some_and(|pid| pid != std::process::id())
    };
    let rd = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let left: Vec<_> = rd.filter(foreign).collect();
    if left.is_empty() {
        return;
    }
    if let Ok(now) = folder_clock(dir) {
        remove_old(&left, now);
    }
}

fn remove_old(left: &[std::fs::DirEntry], now: SystemTime) {
    for e in left.iter().filter(|e| !touched_lately(&e.path(), now)) {
        let _ = match e.file_type() {
            Ok(t) if t.is_dir() => std::fs::remove_dir_all(e.path()),
            _ => std::fs::remove_file(e.path()),
        };
    }
}

fn temp_path(to: &Path) -> PathBuf {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let name: String = name.chars().take(40).collect();
    let tmp = format!(".{name}.{}.copy.tmp", std::process::id());
    free_path(&to.with_file_name(tmp), false)
}

fn give_name(tmp: &Path, dir: &Path, name: &str, is_dir: bool) -> io::Result<PathBuf> {
    for n in 1..10_000 {
        let to = dir.join(numbered(name, is_dir, n));
        if is_dir {
            if std::fs::symlink_metadata(&to).is_ok() {
                continue;
            }
        } else {
            match std::fs::File::create_new(&to) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                r => drop(r?),
            }
        }
        return match std::fs::rename(tmp, &to) {
            Err(e) => {
                if !is_dir {
                    let _ = std::fs::remove_file(&to);
                }
                Err(e)
            }
            Ok(()) => Ok(to),
        };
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
    fn a_copy_for_a_move_takes_its_place_only_when_the_original_is_unchanged() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst) = (
            create_dir(t.path(), "src").unwrap(),
            create_dir(t.path(), "dst").unwrap(),
        );
        std::fs::create_dir(src.join("sub")).unwrap();
        std::fs::write(src.join("sub/n.md"), "one").unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let f = std::fs::File::options()
            .write(true)
            .open(src.join("sub/n.md"))
            .unwrap();
        f.set_modified(old).unwrap();
        drop(f);
        let to = dst.join("new");
        let none_left = || std::fs::read_dir(&dst).unwrap().count() == 0;

        let copy = CopyForMove::new(&src, &to).unwrap();
        assert!(!to.exists() && !none_left());
        std::fs::write(src.join("sub/late.md"), "late").unwrap();
        assert!(copy.take_place().is_err() && none_left());
        drop(CopyForMove::new(&src, &to).unwrap());
        assert!(none_left(), "a move that is given up leaves nothing");

        CopyForMove::new(&src, &to).unwrap().take_place().unwrap();
        let moved = to.join("sub/n.md");
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "one");
        assert_eq!(std::fs::metadata(&moved).unwrap().modified().unwrap(), old);
        assert!(src.join("sub/n.md").exists(), "the caller removes it");
        assert!(CopyForMove::new(&src, &to).unwrap().take_place().is_err());
        assert_eq!(
            std::fs::read_dir(&dst).unwrap().count(),
            1,
            "never replaced"
        );
        assert!(CopyForMove::new(&src, &src.join("sub/in")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_copy_through_a_junction_into_the_same_folder_does_not_copy_itself() {
        let t = tempfile::tempdir().unwrap();
        let a = create_dir(t.path(), "A").unwrap();
        std::fs::write(a.join("n.md"), "x").unwrap();
        let sub = create_dir(&a, "sub").unwrap();
        let link = t.path().join("J");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&link, &sub])
            .output()
            .unwrap();
        assert!(made.status.success());
        let to = copy_as(&a, &link, "A", &mut |_| {}).unwrap();
        let mut names: Vec<_> = stamps(&to)
            .unwrap()
            .into_iter()
            .map(|s| s.0.strip_prefix(&to).unwrap().to_path_buf())
            .collect();
        names.sort();
        assert_eq!(names, ["", "n.md", "sub"].map(PathBuf::from));
    }

    #[test]
    fn a_copy_gets_its_name_only_when_it_is_complete() {
        let t = tempfile::tempdir().unwrap();
        let (src, dst) = (
            create_dir(t.path(), "src").unwrap(),
            create_dir(t.path(), "dst").unwrap(),
        );
        std::fs::write(src.join("note.md"), "hello").unwrap();
        let names = |d: &Path| -> Vec<String> {
            std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        };
        for (from, name) in [(src.join("note.md"), "note.md"), (src.clone(), "src")] {
            let mut during = Vec::new();
            copy_into(&from, &dst, &mut |_| during = names(&dst)).unwrap();
            assert!(
                during.iter().any(|n| n.ends_with(".tmp")) && !during.iter().any(|n| n == name),
                "{during:?}"
            );
            assert!(names(&dst).iter().any(|n| n == name));
        }
        assert!(names(&dst).iter().all(|n| !n.ends_with(".tmp")));
        let long = src.join(format!("{}.md", "n".repeat(250)));
        std::fs::write(&long, "x").unwrap();
        assert!(copy_into(&long, &dst, &mut |_| {}).is_ok());
        std::fs::remove_file(&long).unwrap();
        assert_eq!(
            std::fs::read_to_string(dst.join("src").join("note.md")).unwrap(),
            "hello"
        );
    }

    #[test]
    fn leftovers_of_an_interrupted_copy_go_and_nothing_else_does() {
        let t = tempfile::tempdir().unwrap();
        let at = |n: &str| t.path().join(n);
        let old = SystemTime::now() - std::time::Duration::from_secs(25 * 3600);
        let age = |p: &Path| {
            let mut open = std::fs::OpenOptions::new();
            #[cfg(windows)]
            std::os::windows::fs::OpenOptionsExt::custom_flags(open.write(true), 0x0200_0000);
            #[cfg(not(windows))]
            open.read(true);
            open.open(p).unwrap().set_modified(old).unwrap();
        };
        let other = std::process::id() + 1;
        let foreign = |n: &str| at(&format!(".{n}.{other}.copy.tmp"));
        let (left, folder, busy) = (foreign("note.md"), foreign("dir"), foreign("busy"));
        let own = temp_path(&at("note.md"));
        std::fs::write(&left, "half").unwrap();
        std::fs::write(&own, "running").unwrap();
        for d in [&folder, &busy] {
            std::fs::create_dir(d).unwrap();
            std::fs::write(d.join("x"), "x").unwrap();
            age(&d.join("x"));
        }
        std::fs::write(busy.join("now"), "x").unwrap();
        let keep = [
            ".note.md.12.tmp",
            ".note.md.x.copy.tmp",
            "note.12.copy.tmp",
            ".note.md.12.copy.tmp.md",
            ".12.copy.tmp",
        ];
        for k in keep {
            std::fs::write(at(k), "mine").unwrap();
            age(&at(k));
        }
        clear_leftovers(t.path());
        assert!(left.exists(), "fresh");
        for p in [&left, &folder, &busy, &own] {
            age(p);
        }
        let entries: Vec<_> = std::fs::read_dir(t.path()).unwrap().flatten().collect();
        remove_old(&entries, old + std::time::Duration::from_secs(60));
        assert!(
            left.exists() && folder.exists(),
            "fresh by a clock a day behind"
        );
        clear_leftovers(t.path());
        assert!(!left.exists() && !folder.exists());
        assert!(own.exists(), "a copy of this process");
        assert_eq!(
            std::fs::read_dir(t.path()).unwrap().count(),
            keep.len() + 2,
            "the clock file is gone"
        );
        assert!(busy.exists(), "a file in it is fresh");
        assert!(keep.iter().all(|k| at(k).exists()));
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

    #[test]
    fn a_failed_replace_leaves_both_files_and_no_leftovers() {
        let t = tempfile::tempdir().unwrap();
        let (from, dst) = (t.path().join("a.md"), t.path().join("d"));
        let to = dst.join("a.md");
        std::fs::create_dir(&dst).unwrap();
        std::fs::write(&from, "new").unwrap();
        std::fs::write(&to, "old").unwrap();
        let no_trash = |_: &Path| Err(io::Error::other("no trash here"));
        assert!(copy_over_with(&from, &to, &mut |_| {}, &no_trash).is_err());
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        assert_eq!((read(&from), read(&to)), ("new".into(), "old".into()));
        assert_eq!(std::fs::read_dir(&dst).unwrap().count(), 1);
        let came_back = |p: &Path| std::fs::write(p, "written meanwhile");
        let e = copy_over_with(&from, &to, &mut |_| {}, &came_back).unwrap_err();
        assert!(e.to_string().contains("in the trash"), "{e}");
        assert_eq!(read(&to), "written meanwhile", "never overwritten");
        assert_eq!(std::fs::read_dir(&dst).unwrap().count(), 1);
        assert!(copy_over(&dst, &to, &mut |_| {}).is_err(), "no folders");
        assert!(copy_over(&from, &dst, &mut |_| {}).is_err(), "no folders");
        assert_eq!(read(&to), "written meanwhile");
    }

    #[test]
    fn two_names_that_differ_only_in_case_are_two_files() {
        let on_disk = |names: &[&str]| {
            let names = names.iter().map(std::ffi::OsString::from);
            spellings(names, "a.md".as_ref())
        };
        assert_eq!(on_disk(&["A.md", "b.md"]), 1);
        assert_eq!(on_disk(&["A.md", "a.md", "b.md"]), 2);
    }

    #[test]
    fn an_occupied_name_is_found_in_the_spelling_on_disk() {
        let names = ["Note.md".into(), "other.md".into(), "NOTE.txt".into()];
        assert_eq!(spelled(&names, "note.md".as_ref()), "Note.md");
        let both = ["Note.md".into(), "note.md".into()];
        assert_eq!(spelled(&both, "note.md".as_ref()), "note.md");
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        assert_eq!(occupied(&p), None);
        assert_eq!(free_path(&p, false), p);
        std::fs::write(&p, "").unwrap();
        assert_eq!(occupied(&p), Some(p.clone()));
        assert_eq!(free_path(&p, false), t.path().join("a (2).md"));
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

    #[cfg(unix)]
    #[test]
    fn a_failed_restore_leaves_nothing_at_the_old_place() {
        let t = tempfile::tempdir().unwrap();
        let (file, dir) = (t.path().join("note"), t.path().join("folder"));
        std::fs::write(&file, "text").unwrap();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "a").unwrap();
        let pipe = std::process::Command::new("mkfifo")
            .arg(dir.join("pipe"))
            .status();
        assert!(pipe.unwrap().success());
        let to = t.path().join("home").join("back");
        for (from, why) in [
            (&file, io::ErrorKind::PermissionDenied),
            (&dir, io::ErrorKind::PermissionDenied),
            (&dir, io::ErrorKind::CrossesDevices),
        ] {
            assert!(move_back(from, &to, &|_, _| Err(why.into())).is_err());
            let left = std::fs::read_dir(t.path().join("home")).unwrap().count();
            assert_eq!(left, 0, "{why:?} leaves something behind");
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "text");
        assert_eq!(std::fs::read_to_string(dir.join("a.md")).unwrap(), "a");
    }

    #[cfg(unix)]
    #[test]
    fn a_restore_to_another_file_system_brings_everything_back() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let home = tempfile::tempdir().unwrap();
        let shm = Path::new("/dev/shm");
        let other = tempfile::tempdir_in(if shm.is_dir() { shm } else { home.path() }).unwrap();
        let crossing = |_: &Path, _: &Path| Err(io::ErrorKind::CrossesDevices.into());
        for rename in [&crossing as Rename<'_>, &|a, b| std::fs::rename(a, b)] {
            let from = home.path().join("folder");
            std::fs::create_dir_all(from.join("sub")).unwrap();
            let note = from.join("sub").join("a.md");
            std::fs::write(&note, "text").unwrap();
            std::fs::set_permissions(&note, PermissionsExt::from_mode(0o640)).unwrap();
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
            let f = std::fs::File::options().write(true).open(&note).unwrap();
            f.set_modified(time).unwrap();
            symlink("gone.md", from.join("dead")).unwrap();
            let to = other.path().join("new").join("folder");
            move_back(&from, &to, rename).unwrap();
            assert!(!from.exists(), "it has left the trash");
            let back = to.join("sub").join("a.md");
            assert_eq!(std::fs::read_to_string(&back).unwrap(), "text");
            let meta = std::fs::metadata(&back).unwrap();
            assert_eq!(meta.modified().unwrap(), time);
            assert_eq!(meta.permissions().mode() & 0o777, 0o640);
            let link = std::fs::read_link(to.join("dead")).unwrap();
            assert_eq!(link, Path::new("gone.md"));
            assert_eq!(std::fs::read_dir(to.parent().unwrap()).unwrap().count(), 1);
            std::fs::remove_dir_all(&to).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_under_a_linked_folder_comes_back_from_the_trash() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, d.path().join("link")).unwrap();
        let p = d.path().join("link").join("a.md");
        std::fs::write(&p, "one").unwrap();
        trash(&p).unwrap();
        assert!(!p.exists());
        restore_from_trash(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "one");
    }
}
