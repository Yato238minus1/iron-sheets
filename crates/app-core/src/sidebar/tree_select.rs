use iron_sheets_core::tree::{TreeEntry, TreeRow};
use rustc_hash::FxHashSet;
use std::path::{Path, PathBuf};

pub fn range(rows: &[TreeRow], from: &Path, to: &Path) -> Vec<TreeEntry> {
    let at = |p: &Path| rows.iter().position(|r| !r.skeleton && r.entry.path == p);
    let Some(j) = at(to) else {
        return Vec::new();
    };
    let i = at(from).unwrap_or(j);
    rows[i.min(j)..=i.max(j)]
        .iter()
        .filter(|r| !r.skeleton && !r.is_root)
        .map(|r| (*r.entry).clone())
        .collect()
}

#[derive(Default)]
pub struct Marks {
    list: Vec<TreeEntry>,
    paths: FxHashSet<PathBuf>,
}

impl Marks {
    pub fn list(&self) -> &[TreeEntry] {
        &self.list
    }

    pub fn has(&self, path: &Path) -> bool {
        self.paths.contains(path)
    }

    pub fn set(&mut self, mut list: Vec<TreeEntry>) {
        self.paths.clear();
        list.retain(|e| self.paths.insert(e.path.clone()));
        self.list = list;
    }

    pub fn toggle(&mut self, e: &TreeEntry) {
        if self.paths.remove(&e.path) {
            self.list.retain(|m| m.path != e.path);
        } else {
            self.paths.insert(e.path.clone());
            self.list.push(e.clone());
        }
    }

    pub fn keep_shown(&mut self, rows: &[TreeRow]) {
        if self.list.is_empty() {
            return;
        }
        let shown = rows.iter().map(|r| r.entry.path.as_path());
        let shown: FxHashSet<&Path> = shown.filter(|p| self.has(p)).collect();
        let mut list = std::mem::take(&mut self.list);
        list.retain(|m| shown.contains(m.path.as_path()));
        self.set(list);
    }

    pub fn picked(&self, e: &TreeEntry) -> Vec<TreeEntry> {
        if !self.has(&e.path) {
            return vec![e.clone()];
        }
        let inside = |m: &&TreeEntry| m.path.ancestors().skip(1).any(|a| self.has(a));
        self.list.iter().filter(|m| !inside(m)).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_core::FileKind;

    fn row(path: &str, depth: u16, is_dir: bool) -> TreeRow {
        TreeRow {
            depth,
            entry: entry(path, is_dir).into(),
            expanded: false,
            is_root: depth == 0,
            skeleton: false,
            note: None,
            folder_note: None,
            empty: false,
        }
    }

    fn entry(path: &str, is_dir: bool) -> TreeEntry {
        TreeEntry {
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            path: PathBuf::from(path),
            is_dir,
            kind: FileKind::from_path(Path::new(path)),
        }
    }

    fn paths(v: &[TreeEntry]) -> Vec<&str> {
        v.iter().filter_map(|e| e.path.to_str()).collect()
    }

    fn rows() -> Vec<TreeRow> {
        let mut skel = row("", 2, false);
        skel.skeleton = true;
        vec![
            row("/r", 0, true),
            row("/r/a", 1, true),
            skel,
            row("/r/b.md", 1, false),
            row("/r/c.md", 1, false),
            row("/s", 0, true),
            row("/s/d.md", 1, false),
        ]
    }

    #[test]
    fn range_takes_the_shown_rows_between_both_ends_in_either_order() {
        let rows = rows();
        let r = |a: &str, b: &str| range(&rows, Path::new(a), Path::new(b));
        assert_eq!(paths(&r("/r/a", "/r/c.md")), ["/r/a", "/r/b.md", "/r/c.md"]);
        assert_eq!(paths(&r("/r/c.md", "/r/a")), ["/r/a", "/r/b.md", "/r/c.md"]);
        assert_eq!(
            paths(&r("/r/b.md", "/s/d.md")),
            ["/r/b.md", "/r/c.md", "/s/d.md"],
            "no workspace roots, no skeletons"
        );
        assert_eq!(paths(&r("/gone.md", "/r/b.md")), ["/r/b.md"], "lost anchor");
        assert!(r("/r/a", "/gone.md").is_empty());
    }

    #[test]
    fn toggle_adds_and_removes_one_entry() {
        let mut m = Marks::default();
        m.toggle(&entry("/r/a", true));
        m.toggle(&entry("/r/b.md", false));
        assert_eq!(paths(m.list()), ["/r/a", "/r/b.md"]);
        assert!(m.has(Path::new("/r/a")));
        m.toggle(&entry("/r/a", true));
        assert_eq!(paths(m.list()), ["/r/b.md"]);
        assert!(!m.has(Path::new("/r/a")));
    }

    #[test]
    fn picked_drops_entries_inside_a_marked_folder() {
        let mut m = Marks::default();
        let folder = entry("/r/a", true);
        m.set(vec![
            entry("/r/a/x.md", false),
            folder.clone(),
            entry("/r/ab.md", false),
            entry("/r/a/sub", true),
        ]);
        assert_eq!(paths(&m.picked(&folder)), ["/r/a", "/r/ab.md"]);
        let other = entry("/r/c.md", false);
        assert_eq!(paths(&m.picked(&other)), ["/r/c.md"], "not marked: alone");
    }

    #[test]
    fn a_file_shown_under_two_roots_is_marked_once() {
        let mut m = Marks::default();
        let note = entry("/r/a/x.md", false);
        m.set(vec![note.clone(), entry("/r/b.md", false), note.clone()]);
        assert_eq!(paths(&m.picked(&note)), ["/r/a/x.md", "/r/b.md"]);
        m.toggle(&note);
        assert_eq!(paths(m.list()), ["/r/b.md"]);
    }

    #[test]
    fn marks_of_rows_that_are_gone_are_dropped_in_order() {
        let mut m = Marks::default();
        m.set(vec![
            entry("/r/c.md", false),
            entry("/gone.md", false),
            entry("/r/a", true),
        ]);
        m.keep_shown(&rows());
        assert_eq!(paths(m.list()), ["/r/c.md", "/r/a"]);
        assert!(!m.has(Path::new("/gone.md")));
    }
}
