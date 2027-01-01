use crate::FileKind;
use crate::index::Index;
use parking_lot::RwLock;
use std::path::{Component, Path, PathBuf};

pub struct TypFile {
    pub path: PathBuf,
    pub root: PathBuf,
    pub text: String,
}

pub fn refs(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or("");
        for kw in ["include", "import"] {
            for (i, _) in line.match_indices(kw) {
                if line[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-')
                {
                    continue;
                }
                let rest = &line[i + kw.len()..];
                let arg = rest.trim_start();
                if arg.len() == rest.len() || !arg.starts_with('"') {
                    continue;
                }
                if let Some(end) = arg[1..].find('"') {
                    let target = &arg[1..=end];
                    if !target.is_empty() && !target.starts_with('@') {
                        out.push(target);
                    }
                }
            }
        }
    }
    out
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn resolve(file: &TypFile, target: &str) -> PathBuf {
    match target.strip_prefix('/') {
        Some(rest) => normalize(&file.root.join(rest)),
        None => normalize(&file.path.parent().unwrap_or(Path::new("")).join(target)),
    }
}

pub fn find_main(opened: &Path, files: &[TypFile]) -> Option<usize> {
    let opened = normalize(opened);
    let targets: Vec<Vec<PathBuf>> = files
        .iter()
        .map(|f| refs(&f.text).into_iter().map(|t| resolve(f, t)).collect())
        .collect();
    let paths: Vec<PathBuf> = files.iter().map(|f| normalize(&f.path)).collect();
    let mut seen = vec![false; files.len()];
    let mut todo = vec![opened.clone()];
    while let Some(p) = todo.pop() {
        for (i, t) in targets.iter().enumerate() {
            if !seen[i] && paths[i] != opened && t.contains(&p) {
                seen[i] = true;
                todo.push(paths[i].clone());
            }
        }
    }
    let included = |i: usize| (0..files.len()).any(|j| seen[j] && targets[j].contains(&paths[i]));
    (0..files.len())
        .filter(|&i| seen[i])
        .min_by_key(|&i| (included(i), &paths[i]))
}

pub fn find_main_in(index: &RwLock<Index>, opened: &Path) -> Option<PathBuf> {
    let paths: Vec<(PathBuf, PathBuf)> = {
        let ix = index.read();
        ix.notes()
            .filter(|m| m.kind == FileKind::Typst)
            .filter_map(|m| Some((m.path.clone(), ix.roots().get(m.root as usize)?.clone())))
            .collect()
    };
    let mut files: Vec<TypFile> = paths
        .into_iter()
        .filter_map(|(path, root)| {
            if std::fs::metadata(&path).is_ok_and(|m| crate::tree::online_only(&m)) {
                return None;
            }
            let max = crate::index::MAX_NOTE_BYTES;
            let text = crate::textio::load_text_bounded(&path, max).ok()?.text;
            Some(TypFile { path, root, text })
        })
        .collect();
    Some(files.swap_remove(find_main(opened, &files)?).path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str, text: &str) -> TypFile {
        TypFile {
            path: PathBuf::from("/w").join(path),
            root: PathBuf::from("/w"),
            text: text.into(),
        }
    }

    #[test]
    fn a_huge_file_is_not_read_to_find_the_main_file() {
        let t = tempfile::tempdir().unwrap();
        let main = t.path().join("main.typ");
        let opened = t.path().join("a.typ");
        std::fs::write(&main, "#include \"a.typ\"\n").unwrap();
        std::fs::write(&opened, "x").unwrap();
        let mut ix = Index::new();
        ix.set_roots(vec![t.path().to_path_buf()]);
        for p in [&main, &opened] {
            let rel = p.file_name().unwrap().to_string_lossy().into_owned();
            let note = crate::index::NoteData {
                mtime_ms: 1,
                size: 1,
                scan: Default::default(),
            };
            ix.insert(p.clone(), 0, rel, FileKind::Typst, Some(note));
        }
        let ix = RwLock::new(ix);
        assert_eq!(find_main_in(&ix, &opened).as_deref(), Some(main.as_path()));
        let file = std::fs::OpenOptions::new().write(true).open(&main).unwrap();
        file.set_len(crate::index::MAX_NOTE_BYTES + 1).unwrap();
        assert_eq!(find_main_in(&ix, &opened), None);
    }

    #[test]
    fn refs_find_include_and_import_paths_but_not_packages_or_comments() {
        let t = "#include \"ch/a.typ\"\n#import \"lib.typ\": *\n#import \"@preview/x:0.1.0\"\n// #include \"no.typ\"\n#let reinclude = 1\n#{ include \"b.typ\" }\n#include(\"no2.typ\")\n";
        assert_eq!(refs(t), ["ch/a.typ", "lib.typ", "b.typ"]);
    }

    #[test]
    fn main_is_the_top_file_that_includes_the_opened_one() {
        let files = [
            f("ch/a.typ", "= A\n#include \"sub/x.typ\""),
            f("ch/sub/x.typ", "x"),
            f("main.typ", "#include \"ch/a.typ\""),
            f("other.typ", "= unrelated"),
            f("lib.typ", "#let f = 1"),
            f("ch/b.typ", "#import \"/lib.typ\": f"),
        ];
        let main = |p: &str| {
            find_main(&PathBuf::from("/w").join(p), &files).map(|i| files[i].path.clone())
        };
        assert_eq!(
            main("ch/sub/x.typ"),
            Some(PathBuf::from("/w/main.typ")),
            "transitive"
        );
        assert_eq!(main("ch/a.typ"), Some(PathBuf::from("/w/main.typ")));
        assert_eq!(
            main("lib.typ"),
            Some(PathBuf::from("/w/ch/b.typ")),
            "root-relative import"
        );
        assert_eq!(main("main.typ"), None, "a main previews itself");
        assert_eq!(main("other.typ"), None);
    }

    #[test]
    fn cycles_end_and_ties_pick_the_first_path() {
        let files = [
            f("b.typ", "#include \"a.typ\""),
            f("a.typ", "#include \"b.typ\""),
            f("z.typ", "#include \"c.typ\""),
            f("y.typ", "#include \"c.typ\""),
            f("c.typ", "c"),
        ];
        let main = |p: &str| {
            find_main(&PathBuf::from("/w").join(p), &files).map(|i| files[i].path.clone())
        };
        assert_eq!(main("a.typ"), Some(PathBuf::from("/w/b.typ")));
        assert_eq!(main("c.typ"), Some(PathBuf::from("/w/y.typ")));
    }
}
