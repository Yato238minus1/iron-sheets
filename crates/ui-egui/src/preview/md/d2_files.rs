use super::d2_render::{Files, MAX_PICTURE_BYTES};
use super::mermaid::Context;
use iron_sheets_app_core::d2::MAX_IMPORT_BYTES;
use iron_sheets_app_core::i18n::tr;
use iron_sheets_core::index::{lexical, lexical_join};
use iron_sheets_md::embed::percent_decode;
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_LINKS: usize = 16;

pub struct NoteFiles {
    context: Context,
    roots: Vec<PathBuf>,
    used: Mutex<BTreeSet<PathBuf>>,
    remote: Mutex<BTreeMap<String, bool>>,
}

fn followed(path: &Path) -> Option<PathBuf> {
    let mut path = std::path::absolute(path).ok()?;
    let mut links = 0;
    'again: loop {
        let mut at = PathBuf::new();
        let mut rest = path.components();
        while let Some(c) = rest.next() {
            at.push(c);
            let Ok(target) = std::fs::read_link(&at) else {
                continue;
            };
            links += 1;
            if links > MAX_LINKS {
                return None;
            }
            let base = at.parent().unwrap_or_else(|| Path::new(""));
            let joined = if target.is_absolute() {
                target
            } else {
                base.join(target)
            };
            path = lexical(&joined.join(rest.as_path()));
            continue 'again;
        }
        return Some(at);
    }
}

pub fn inside(roots: &[PathBuf], path: &Path) -> Option<PathBuf> {
    let path = lexical(&std::path::absolute(path).ok()?);
    let under = |p: &Path, real: bool| {
        roots.iter().any(|r| {
            let r = if real { followed(r) } else { Some(r.clone()) };
            r.is_some_and(|r| p.starts_with(r))
        })
    };
    if !under(&path, false) {
        return None;
    }
    let real = followed(&path)?;
    under(&real, true).then_some(real)
}

fn read(path: &Path, max: usize, allowed: impl Fn() -> bool) -> Option<Vec<u8>> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut b = Vec::new();
    let f = std::fs::File::open(path).ok()?;
    if !f.metadata().ok()?.is_file() || !allowed() {
        return None;
    }
    f.take(max as u64 + 1).read_to_end(&mut b).ok()?;
    (b.len() <= max).then_some(b)
}

impl NoteFiles {
    pub fn new(context: &Context) -> Self {
        let roots = context
            .index
            .as_ref()
            .map(|ix| ix.read().roots().to_vec())
            .unwrap_or_default();
        NoteFiles {
            context: context.clone(),
            roots,
            used: Mutex::default(),
            remote: Mutex::default(),
        }
    }

    pub fn used(&self) -> Vec<PathBuf> {
        self.used.lock().iter().cloned().collect()
    }

    pub fn remote(&self) -> Vec<String> {
        self.remote.lock().keys().cloned().collect()
    }

    pub fn missing(&self) -> Vec<String> {
        let all = self.remote.lock();
        let unread = all.iter().filter(|(_, read)| !**read);
        unread.map(|(url, _)| url.clone()).collect()
    }

    fn read_inside(&self, path: &Path, max: usize) -> Option<Vec<u8>> {
        let real = inside(&self.roots, path)?;
        let same = || inside(&self.roots, path).as_ref() == Some(&real);
        read(&real, max, same)
    }

    fn local(&self, name: &str, max: usize) -> Option<Vec<u8>> {
        let note = &self.context.note;
        let path = lexical_join(note.parent()?, name);
        self.used.lock().insert(path.clone());
        if let Some(b) = self.read_inside(&path, max) {
            return Some(b);
        }
        let ix = self.context.index.as_ref()?;
        let other = ix.read().resolve_file(name, Some(note))?;
        self.used.lock().insert(other.clone());
        self.read_inside(&other, max)
    }
}

impl Files for NoteFiles {
    fn import(&self, path: &str) -> Result<Vec<u8>, String> {
        self.local(path, MAX_IMPORT_BYTES).ok_or_else(|| {
            tr("the workspace folders have no such file, or it is larger than 1 MB").into()
        })
    }

    fn picture(&self, source: &str) -> Option<Vec<u8>> {
        if source.starts_with("http://") || source.starts_with("https://") {
            let path = self.context.remote.get(source);
            let bytes = path.and_then(|p| read(p, MAX_PICTURE_BYTES, || true));
            let mut remote = self.remote.lock();
            remote.insert(source.to_owned(), bytes.is_some());
            return bytes;
        }
        self.local(&percent_decode(source), MAX_PICTURE_BYTES)
    }
}

#[cfg(test)]
pub fn with_roots(context: &Context, roots: Vec<PathBuf>) -> NoteFiles {
    NoteFiles {
        roots,
        ..NoteFiles::new(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_core::index::Index;
    use parking_lot::RwLock;
    use std::sync::Arc;

    fn notes() -> (tempfile::TempDir, NoteFiles) {
        let t = tempfile::tempdir().unwrap();
        let context = Context {
            note: t.path().join("notes/n.md"),
            ..Default::default()
        };
        let root = t.path().join("notes");
        std::fs::create_dir(&root).unwrap();
        (t, with_roots(&context, vec![root]))
    }

    #[test]
    fn a_file_over_its_limit_is_not_read() {
        let (t, f) = notes();
        let sized = |name: &str, bytes: usize| {
            let file = std::fs::File::create(t.path().join("notes").join(name)).unwrap();
            file.set_len(bytes as u64).unwrap();
        };
        sized("full.d2", MAX_IMPORT_BYTES);
        sized("over.d2", MAX_IMPORT_BYTES + 1);
        sized("full.png", MAX_PICTURE_BYTES);
        sized("over.png", MAX_PICTURE_BYTES + 1);
        assert_eq!(f.import("full.d2").unwrap().len(), MAX_IMPORT_BYTES);
        assert_eq!(f.picture("full.png").unwrap().len(), MAX_PICTURE_BYTES);
        assert!(f.import("over.d2").is_err());
        assert!(f.picture("over.png").is_none());
    }

    #[test]
    fn a_web_picture_that_cannot_be_read_any_more_is_missing() {
        let t = tempfile::tempdir().unwrap();
        let urls = ["https://a.b/here.png", "https://a.b/gone.png"];
        let path = |u: &str| t.path().join(&u[12..]);
        std::fs::write(path(urls[0]), "x").unwrap();
        let context = Context {
            remote: urls.map(|u| (u.to_owned(), path(u))).into(),
            ..Default::default()
        };
        let f = NoteFiles::new(&context);
        assert_eq!(urls.map(|u| f.picture(u).is_some()), [true, false]);
        assert_eq!(f.missing(), [urls[1]]);
        assert_eq!(f.remote().len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_turns_into_a_link_on_the_way_stays_shut() {
        let (t, f) = notes();
        let root = t.path().join("notes");
        std::fs::write(t.path().join("secret"), "secret").unwrap();
        let start = std::sync::Barrier::new(2);
        let rounds = 3000;
        for i in 0..rounds {
            std::fs::write(root.join(format!("{i}")), "own").unwrap();
            std::os::unix::fs::symlink("../secret", root.join(format!("{i}.link"))).unwrap();
        }
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..rounds {
                    start.wait();
                    (0..i % 100 * 20).for_each(|_| std::hint::spin_loop());
                    let (from, to) = (format!("{i}.link"), format!("{i}"));
                    std::fs::rename(root.join(from), root.join(to)).unwrap();
                }
            });
            let read = |i| {
                start.wait();
                f.import(&format!("{i}")).unwrap_or_default()
            };
            let secrets = (0..rounds).filter(|i| read(*i) == b"secret").count();
            assert_eq!(secrets, 0);
        });
    }

    #[test]
    fn only_files_inside_the_workspace_folders_are_read() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("notes");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(t.path().join("secret.d2"), "s").unwrap();
        std::fs::write(root.join("a b.d2"), "a").unwrap();
        std::fs::write(root.join("sub/x.svg"), "x").unwrap();
        let mut ix = Index::new();
        ix.insert_plain_file(root.join("seen.d2"), 0, "seen.d2".into());
        let files = |roots: Vec<PathBuf>, note: PathBuf| {
            let context = Context {
                note,
                ..Default::default()
            };
            with_roots(&context, roots)
        };
        let f = files(vec![root.clone()], root.join("sub/n.md"));
        assert_eq!(f.import("../a b.d2").unwrap(), b"a");
        assert_eq!(f.picture("../a%20b.d2").unwrap(), b"a");
        assert_eq!(f.picture("./x.svg").unwrap(), b"x");
        assert!(f.import("../../secret.d2").is_err());

        assert!(f.import("../sub").is_err(), "a folder");
        let secret = t.path().join("secret.d2");
        for far in [
            "C:\\secret.d2",
            "C:/secret.d2",
            "C:secret.d2",
            "\\\\server\\share\\secret.d2",
            "//server/share/secret.d2",
            "\\\\?\\C:\\secret.d2",
            "..\\..\\secret.d2",
            "../sub/../../secret.d2",
            &format!("file://{}", secret.display()),
            &secret.to_string_lossy(),
        ] {
            assert!(f.import(far).is_err(), "{far}");
            assert!(f.picture(far).is_none(), "{far}");
        }
        assert!(f.used().contains(&root.join("a b.d2")));
        assert!(f.picture("https://a.b/x.png").is_none());
        assert_eq!(f.remote(), ["https://a.b/x.png"]);
        assert!(files(vec![], root.join("n.md")).import("a b.d2").is_err());
        assert!(
            NoteFiles::new(&Context {
                index: Some(Arc::new(RwLock::new(ix))),
                ..Default::default()
            })
            .import("a b.d2")
            .is_err()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(t.path().join("secret.d2"), root.join("out.d2")).unwrap();
            symlink(t.path(), root.join("up")).unwrap();
            symlink("a b.d2", root.join("in.d2")).unwrap();
            symlink("loop.d2", root.join("loop.d2")).unwrap();
            let f = files(vec![root.clone()], root.join("n.md"));
            assert!(f.import("out.d2").is_err());
            assert!(f.import("up/secret.d2").is_err());
            assert!(f.import("loop.d2").is_err());
            assert_eq!(f.import("in.d2").unwrap(), b"a");
            assert_eq!(f.import("up/notes/a b.d2").unwrap(), b"a");
            symlink(&root, t.path().join("linked")).unwrap();
            let l = t.path().join("linked");
            let f = files(vec![l.clone()], l.join("n.md"));
            assert_eq!(f.import("a b.d2").unwrap(), b"a");
        }
    }
}
