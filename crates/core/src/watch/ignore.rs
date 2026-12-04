use crate::glob::ExcludeSet;
use std::path::{Component, Path, PathBuf};

pub(super) fn matching_root<'a>(
    path: &'a Path,
    roots: &'a [PathBuf],
) -> Option<(&'a PathBuf, &'a Path)> {
    let mut best: Option<(&PathBuf, &Path, usize)> = None;
    for r in roots {
        if let Ok(rel) = path.strip_prefix(r) {
            let depth = r.components().count();
            if best.is_none_or(|(_, _, d)| depth > d) {
                best = Some((r, rel, depth));
            }
        }
    }
    best.map(|(r, rel, _)| (r, rel))
}

pub(super) fn ignored_rel(rel: &Path, excludes: &ExcludeSet, rel_buf: &mut String) -> bool {
    rel_buf.clear();
    let has_excludes = !excludes.is_empty();
    for comp in rel.components() {
        if let Component::Normal(os) = comp {
            let name = os.to_string_lossy();
            if name.starts_with('.') {
                return true;
            }
            if has_excludes {
                if !rel_buf.is_empty() {
                    rel_buf.push('/');
                }
                rel_buf.push_str(&name);
                if excludes.matches(rel_buf, &name) {
                    return true;
                }
            }
        }
    }
    false
}

pub(super) fn should_ignore(
    path: &Path,
    roots: &[PathBuf],
    excludes: &ExcludeSet,
    rel_buf: &mut String,
) -> bool {
    matching_root(path, roots).is_none_or(|(_, rel)| ignored_rel(rel, excludes, rel_buf))
}

#[cfg(test)]
pub(super) fn hidden_under_roots(path: &Path, roots: &[PathBuf]) -> bool {
    let mut scratch = String::new();
    should_ignore(path, roots, &ExcludeSet::default(), &mut scratch)
}

#[cfg(target_os = "linux")]
pub(super) fn is_allowed_dir(
    dir: &Path,
    roots: &[PathBuf],
    excludes: &ExcludeSet,
    rel_buf: &mut String,
) -> bool {
    matching_root(dir, roots).is_some_and(|(_, rel)| !ignored_rel(rel, excludes, rel_buf))
}

#[cfg(target_os = "linux")]
pub(super) fn rel_string(rel: &Path) -> String {
    let mut out = String::new();
    for comp in rel.components() {
        if let Component::Normal(os) = comp {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(&os.to_string_lossy());
        }
    }
    out
}
