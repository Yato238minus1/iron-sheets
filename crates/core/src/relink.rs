use crate::index::{Index, fold, lexical_join};
use crate::kind::FileKind;
use crate::links::{LinkSpan, scan_markdown_spans};
use crate::textio;
use crate::typst_paths;
use rustc_hash::{FxHashMap, FxHashSet};
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Default)]
pub struct Plan {
    moves: FxHashMap<PathBuf, PathBuf>,
    resolved: FxHashMap<(PathBuf, String), PathBuf>,
    taken: FxHashSet<PathBuf>,
    roots: Vec<PathBuf>,
    wanted: FxHashMap<PathBuf, PathBuf>,
    names: Vec<String>,
    pub notes: Vec<PathBuf>,
    pub linking: usize,
    pub unread: usize,
}

fn lower<'a>(s: &str, buf: &'a mut [u8; 64]) -> std::borrow::Cow<'a, str> {
    if s.len() <= buf.len() && s.is_ascii() {
        buf[..s.len()].copy_from_slice(s.as_bytes());
        buf[..s.len()].make_ascii_lowercase();
        return std::borrow::Cow::Borrowed(
            std::str::from_utf8(&buf[..s.len()]).unwrap_or_default(),
        );
    }
    std::borrow::Cow::Owned(fold(s))
}

fn lc(s: Option<&std::ffi::OsStr>) -> String {
    s.map(|s| fold(&s.to_string_lossy())).unwrap_or_default()
}

pub fn rel_path(from_dir: &Path, to: &Path) -> Option<String> {
    let (a, b): (Vec<Component>, Vec<Component>) =
        (from_dir.components().collect(), to.components().collect());
    let n = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if n == 0 && a.first() != b.first() {
        return None;
    }
    let ups = std::iter::repeat_n("..".to_string(), a.len() - n);
    Some(
        ups.chain(
            b[n..]
                .iter()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()),
        )
        .collect::<Vec<_>>()
        .join("/"),
    )
}

fn sorted_names<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Vec<String> {
    let mut names: Vec<_> = paths.map(|p| p.to_string_lossy().into_owned()).collect();
    names.sort_unstable();
    names
}

impl Plan {
    pub fn build(index: &Index, wanted: &[(PathBuf, PathBuf)]) -> Plan {
        let to_of: FxHashMap<&Path, &Path> = wanted.iter().map(|(a, b)| (&**a, &**b)).collect();
        let moves: FxHashMap<PathBuf, PathBuf> = index
            .files()
            .filter_map(|f| {
                let (from, to) = f.path.ancestors().find_map(|a| to_of.get_key_value(a))?;
                let new = if f.path == *from {
                    to.to_path_buf()
                } else {
                    to.join(f.path.strip_prefix(from).unwrap_or(Path::new("")))
                };
                Some((f.path.to_path_buf(), new))
            })
            .collect();
        let olds: FxHashSet<PathBuf> = moves
            .keys()
            .cloned()
            .chain(wanted.iter().map(|(_, to)| to.clone()))
            .collect();
        let names: FxHashSet<String> = moves
            .keys()
            .flat_map(|p| {
                [
                    lc(p.file_name()),
                    lc(p.file_stem()),
                    FileKind::note_stem(p)
                        .map(|s| fold(s.trim()))
                        .unwrap_or_default(),
                ]
            })
            .collect();
        let link_name = |p: &Path| {
            let note = FileKind::from_path(p).is_note();
            let stem = FileKind::note_stem(p).filter(|_| note);
            let name = stem.map_or_else(|| lc(p.file_name()), |s| fold(s.trim()));
            (note, name)
        };
        let mut same: FxHashMap<_, usize> = FxHashMap::default();
        if wanted.len() > 1 {
            for new in moves.values() {
                *same.entry(link_name(new)).or_default() += 1;
            }
        }
        let twice = |new: &Path| same.get(&link_name(new)).is_some_and(|n| *n > 1);
        let taken = moves
            .values()
            .filter(|n| twice(n) || index.name_taken(n, &olds))
            .cloned()
            .collect();
        let mut plan = Plan {
            moves,
            taken,
            roots: index.roots().to_vec(),
            wanted: wanted.iter().cloned().collect(),
            names: sorted_names(wanted.iter().map(|w| &w.0)),
            ..Default::default()
        };
        let mut buf = [0u8; 64];
        for n in index.notes().filter(|n| n.kind == FileKind::Markdown) {
            plan.unread += usize::from(n.mtime_ms == 0);
            let moved_note = plan.moves.contains_key(&n.path);
            let (mut hit, mut any) = (false, false);
            for l in &n.links {
                if !moved_note
                    && !names.contains(&*lower(
                        l.target.rsplit(['/', '\\']).next().unwrap_or(""),
                        &mut buf,
                    ))
                {
                    continue;
                }
                let Some(p) = index.resolve_file(&l.target, Some(&n.path)) else {
                    continue;
                };
                let moves_p = plan.moves.contains_key(&p);
                hit |= moves_p && !moved_note && plan.may_change(&l.target, &p);
                if moves_p || moved_note {
                    plan.resolved.insert((n.path.clone(), l.target.clone()), p);
                    any = true;
                }
            }
            plan.linking += usize::from(hit);
            if any {
                plan.notes.push(n.path.clone());
            }
        }
        for n in index.notes().filter(|n| !n.file_args.is_empty()) {
            let moved_note = plan.moves.contains_key(&n.path);
            let (mut hit, mut any) = (false, false);
            for arg in &n.file_args {
                if arg.built {
                    any |= plan.breaks(&n.path, &arg.target);
                    continue;
                }
                let Some(mut p) = plan.typst_file(&n.path, &arg.target) else {
                    continue;
                };
                if let Some((file, _)) = arg.target.split_once('#')
                    && !index.has_file(&p)
                {
                    p = plan.typst_file(&n.path, file).unwrap_or(p);
                }
                let moves_p = plan.moves.contains_key(&p);
                if moves_p || (moved_note && index.has_file(&p)) {
                    hit |= moves_p && !moved_note;
                    any = true;
                    plan.resolved
                        .insert((n.path.clone(), arg.target.clone()), p);
                }
            }
            plan.linking += usize::from(hit);
            if any {
                plan.notes.push(n.path.clone());
            }
        }
        plan.notes.sort();
        plan
    }

    pub fn links_to(index: &Index, path: &Path) -> FxHashSet<(PathBuf, String)> {
        Plan::build(index, &[(path.into(), path.into())])
            .resolved
            .into_iter()
            .filter(|((note, _), file)| note != path && file == path)
            .map(|(link, _)| link)
            .collect()
    }

    pub fn leave(&mut self, links: &FxHashSet<(PathBuf, String)>) {
        self.resolved.retain(|link, _| !links.contains(link));
    }

    pub fn stays(&mut self, from: &Path) {
        self.moves.retain(|p, _| !p.starts_with(from));
        let name = from.to_string_lossy().into_owned();
        if self.wanted.remove(from).is_some()
            && let Ok(i) = self.names.binary_search(&name)
        {
            self.names.remove(i);
        }
    }

    fn may_change(&self, target: &str, old: &Path) -> bool {
        let new = self.new_of(old);
        new.file_name() != old.file_name()
            || self.taken.contains(&new)
            || (new.parent() != old.parent()
                && (target.contains(['/', '\\']) || Path::new(target).extension().is_some()))
    }

    pub fn new_of(&self, p: &Path) -> PathBuf {
        self.moves
            .get(p)
            .cloned()
            .unwrap_or_else(|| p.to_path_buf())
    }

    fn root_of(&self, p: &Path) -> Option<&PathBuf> {
        self.roots
            .iter()
            .filter(|r| p.starts_with(r))
            .max_by_key(|r| r.components().count())
    }

    fn typst_file(&self, note: &Path, target: &str) -> Option<PathBuf> {
        Some(match target.strip_prefix('/') {
            Some(t) => lexical_join(self.root_of(note)?, t),
            None => lexical_join(note.parent()?, target),
        })
    }

    fn typst_target(&self, target: &str, old: &Path, note_old: &Path) -> Result<String, ()> {
        let (new, note_new) = (self.place(old), self.place(note_old));
        let rel = |note: &Path, file: &Path| {
            if target.starts_with('/') {
                Some(format!("/{}", self.root_rel(file)?))
            } else {
                rel_path(note.parent()?, file)
            }
        };
        let apart = |note: &Path, file: &Path| self.root_of(note) != self.root_of(file);
        if apart(&note_new, &new) && !apart(note_old, old) {
            return Err(());
        }
        let path = rel(&note_new, &new).ok_or(())?;
        if rel(note_old, old).as_deref() == Some(path.as_str()) {
            return Ok(target.to_string());
        }
        let dot = target.starts_with("./") && !path.starts_with("../");
        Ok(if dot { format!("./{path}") } else { path })
    }

    fn breaks(&self, note: &Path, prefix: &str) -> bool {
        let Some(start) = self.typst_file(note, prefix) else {
            return false;
        };
        let whole = prefix.is_empty() || prefix.ends_with('/');
        let folder = if whole { Some(&*start) } else { start.parent() };
        let stays = folder.is_some_and(|dir| {
            self.typst_target(prefix, dir, note)
                .is_ok_and(|now| now == prefix)
        });
        let start = start.to_string_lossy();
        let first = self.names.partition_point(|n| **n < *start);
        let mut near = self.names[first..]
            .iter()
            .take_while(|n| n.starts_with(&*start))
            .filter(|n| !whole || Path::new(n).starts_with(&*start));
        !stays || (!prefix.is_empty() && near.any(|from| !note.starts_with(from)))
    }

    fn place(&self, p: &Path) -> PathBuf {
        let moved = |from: &Path| {
            let rest = p.strip_prefix(from).ok()?;
            let to = self.wanted.get(from)?;
            Some(to.components().chain(rest.components()).collect())
        };
        p.ancestors()
            .find_map(moved)
            .unwrap_or_else(|| p.to_path_buf())
    }

    fn root_rel(&self, p: &Path) -> Option<String> {
        let root = self.root_of(p)?;
        Some(
            p.strip_prefix(root)
                .ok()?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/"),
        )
    }

    fn retarget(
        &self,
        sp: &LinkSpan,
        w: &str,
        old: &Path,
        note_old: &Path,
        note_new: &Path,
    ) -> Result<Option<String>, ()> {
        let new = self.new_of(old);
        let wlc = fold(w);
        let last = wlc.rsplit(['/', '\\']).next().unwrap_or("");
        let old_note_stem = FileKind::note_stem(old)
            .map(|s| fold(s.trim()))
            .unwrap_or_default();
        if last != lc(old.file_name()) && last != lc(old.file_stem()) && last != old_note_stem {
            return Ok(None);
        }
        let is_old_exc_md = FileKind::is_excalidraw_md(old);
        let old_ext = if is_old_exc_md {
            "excalidraw.md".to_string()
        } else {
            lc(old.extension())
        };
        let had_ext = !old_ext.is_empty() && wlc.ends_with(&format!(".{old_ext}"));
        let had_exc_ext = is_old_exc_md && wlc.ends_with(".excalidraw");
        let finish = |s: String| {
            if !had_ext && !had_exc_ext && FileKind::from_path(&new).is_note() {
                if FileKind::is_excalidraw_md(&new) {
                    const SUF: &str = ".excalidraw.md";
                    if s.len() > SUF.len()
                        && s.as_bytes()[s.len() - SUF.len()..].eq_ignore_ascii_case(SUF.as_bytes())
                    {
                        return s[..s.len() - SUF.len()].to_string();
                    }
                }
                if let Some(e) = new.extension() {
                    return s
                        .strip_suffix(&format!(".{}", e.to_string_lossy()))
                        .map(str::to_string)
                        .unwrap_or(s);
                }
            } else if had_exc_ext
                && FileKind::is_excalidraw_md(&new)
                && s.len() > 3
                && s[s.len() - 3..].eq_ignore_ascii_case(".md")
            {
                return s[..s.len() - 3].to_string();
            }
            s
        };
        let dir = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
        let r = if !sp.wiki || w.starts_with("./") || w.starts_with("../") {
            let Some(new_rel) = rel_path(&dir(note_new), &new) else {
                return Ok(None);
            };
            if rel_path(&dir(note_old), old).as_deref() == Some(new_rel.as_str()) {
                return Ok(None);
            }
            let mut r = finish(new_rel);
            if w.starts_with("./") && !r.starts_with("../") {
                r.insert_str(0, "./");
            }
            r
        } else {
            if new == old {
                return Ok(None);
            }
            let name = if w.contains(['/', '\\']) || self.taken.contains(&new) {
                match self
                    .root_rel(&new)
                    .or_else(|| rel_path(&dir(note_new), &new))
                {
                    Some(r) => r,
                    None => return Ok(None),
                }
            } else {
                new.file_name().ok_or(())?.to_string_lossy().into_owned()
            };
            finish(name)
        };
        let bad: &[char] = if sp.wiki {
            &['#', '|', ']', '[', '^']
        } else if sp.angle {
            &['<', '>']
        } else {
            &[]
        };
        if r.contains(bad) {
            Err(())
        } else {
            Ok(Some(r))
        }
    }
}

#[derive(Debug, Default)]
pub struct Rewrite {
    pub text: Option<String>,
    pub links: usize,
    pub skipped: usize,
    pub unclosed: bool,
}

fn names_file(target: &str, note: &Path, file: &Path) -> bool {
    let slashed = |s: &str| fold(&s.replace('\\', "/"));
    let file = slashed(&file.to_string_lossy());
    let t = slashed(target.trim());
    let beside = lexical_join(note.parent().unwrap_or(Path::new("")), &t);
    if slashed(&beside.to_string_lossy()) == file {
        return true;
    }
    let mut t = t.as_str();
    while let Some(r) = t.strip_prefix("../").or_else(|| t.strip_prefix("./")) {
        t = r;
    }
    file.strip_suffix(t).is_some_and(|dir| dir.ends_with('/'))
}

fn encode_fragment(s: &str) -> String {
    s.replace("\\(", "(")
        .replace("\\)", ")")
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

pub fn rewrite(text: &str, note_old: &Path, plan: &Plan) -> Rewrite {
    if FileKind::from_path(note_old) == FileKind::Typst {
        return rewrite_typst(text, note_old, plan);
    }
    let scan = scan_markdown_spans(text);
    let note_new = plan.new_of(note_old);
    let mut starts = vec![0usize];
    starts.extend(
        text.bytes()
            .enumerate()
            .filter(|&(_, b)| b == b'\n')
            .map(|(i, _)| i + 1),
    );
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut skipped = 0;
    for (l, sp) in scan.links.iter().zip(&scan.spans) {
        let Some(old) = plan
            .resolved
            .get(&(note_old.to_path_buf(), l.target.clone()))
        else {
            continue;
        };
        if sp.spaced_end.is_some() && !names_file(&l.target, note_old, old) {
            continue;
        }
        let Ok(r) = plan.retarget(sp, &l.target, old, note_old, &note_new) else {
            skipped += 1;
            continue;
        };
        let Some(mut r) = r else { continue };
        if !sp.wiki && !sp.angle {
            r = r
                .replace('%', "%25")
                .replace(' ', "%20")
                .replace('(', "%28")
                .replace(')', "%29")
                .replace('#', "%23")
                .replace('?', "%3F")
                .replace('<', "%3C")
                .replace('>', "%3E");
        }
        let Some(at) = starts.get(sp.line as usize) else {
            continue;
        };
        let (s, mut e) = (at + sp.start, at + sp.end);
        if let Some(end) = sp.spaced_end.map(|end| at + end) {
            r.push_str(&encode_fragment(text.get(e..end).unwrap_or_default()));
            e = end;
        }
        if text.get(s..e).is_some_and(|old| old != r) {
            edits.push((s, e, r));
        }
    }
    apply(text, edits, skipped)
}

fn rewrite_typst(text: &str, note_old: &Path, plan: &Plan) -> Rewrite {
    let (mut edits, mut skipped) = (Vec::new(), 0);
    let typst_paths::Found {
        args,
        imports,
        unclosed,
    } = typst_paths::find(text);
    for (span, arg) in args {
        if arg.built {
            skipped += usize::from(plan.breaks(note_old, &arg.target));
            continue;
        }
        let Some(old) = plan
            .resolved
            .get(&(note_old.to_path_buf(), arg.target.clone()))
        else {
            continue;
        };
        let whole = plan.typst_file(note_old, &arg.target).as_ref() == Some(old);
        let cut = arg.target.find('#').filter(|_| !whole);
        let (file, part) = arg.target.split_at(cut.unwrap_or(arg.target.len()));
        match plan.typst_target(file, old, note_old) {
            Ok(new) if new == file => {}
            Ok(new) if part.is_empty() || !new.contains('#') => {
                let mut put = typst_paths::escape(&(new.clone() + part));
                let mut end = span.end;
                if let Ok(i) = imports.binary_search_by_key(&span.start, |i| i.path.start) {
                    let alias = &imports[i].alias;
                    put.push('"');
                    put += &typst_paths::alias_after_rename(&text[alias.clone()], file, &new);
                    end = alias.end;
                }
                edits.push((span.start, end, put));
            }
            _ => skipped += 1,
        }
    }
    if unclosed {
        return Rewrite {
            skipped: skipped + edits.len(),
            unclosed,
            ..Default::default()
        };
    }
    apply(text, edits, skipped)
}

fn apply(text: &str, mut edits: Vec<(usize, usize, String)>, skipped: usize) -> Rewrite {
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(text.len() + 32);
    let (mut at, mut links) = (0, 0);
    for (s, e, r) in &edits {
        if *s < at {
            continue;
        }
        out.push_str(&text[at..*s]);
        out.push_str(r);
        at = *e;
        links += 1;
    }
    out.push_str(&text[at..]);
    Rewrite {
        text: (links > 0).then_some(out),
        links,
        skipped,
        unclosed: false,
    }
}

pub fn changed_lines(text: &str, note_old: &Path, plan: &Plan) -> Vec<(usize, String, String)> {
    let Some(new) = rewrite(text, note_old, plan).text else {
        return Vec::new();
    };
    text.lines()
        .zip(new.lines())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| (i + 1, a.trim().to_string(), b.trim().to_string()))
        .collect()
}

pub fn rewrite_file(note_old: &Path, plan: &Plan) -> io::Result<Rewrite> {
    rewrite_file_with(note_old, plan, || ())
}

fn rewrite_file_with(
    note_old: &Path,
    plan: &Plan,
    before_swap: impl FnOnce(),
) -> io::Result<Rewrite> {
    let path = plan.new_of(note_old);
    let stamp = |m: &std::fs::Metadata| (m.modified().ok(), m.len());
    let meta = std::fs::symlink_metadata(&path)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::other("symbolic link"));
    }
    if meta.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "read-only file",
        ));
    }
    let l = textio::load_text_bounded(&path, crate::index::MAX_NOTE_BYTES)?;
    if l.lossy {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not valid UTF-8",
        ));
    }
    let mut r = rewrite(&l.text, note_old, plan);
    let Some(text) = r.text.take() else {
        return Ok(r);
    };
    let bytes = textio::encode_text(&text, l.line_ending, l.bom);
    textio::write_checked(&path, &bytes, |file| {
        before_swap();
        let now = std::fs::symlink_metadata(file).map(|m| stamp(&m)).ok();
        if now != Some(stamp(&meta)) || l.mtime != meta.modified().ok() {
            return Err(io::Error::other("changed meanwhile"));
        }
        Ok(())
    })?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{scan_markdown, scan_typst};

    const R: &str = "/r";

    fn ix(files: &[(&str, &str)]) -> Index {
        let mut ix = Index::new();
        ix.set_roots(vec![PathBuf::from(R)]);
        for (rel, text) in files {
            let path = Path::new(R).join(rel);
            let kind = FileKind::from_path(&path);
            let note = kind.is_note().then(|| crate::index::NoteData {
                mtime_ms: 1,
                size: 1,
                scan: if kind == FileKind::Typst {
                    scan_typst(text)
                } else {
                    scan_markdown(text)
                },
            });
            ix.insert(path, 0, rel.to_string(), kind, note);
        }
        ix
    }

    fn build(index: &Index, from: &Path, to: &Path) -> Plan {
        Plan::build(index, &[(from.into(), to.into())])
    }

    fn p(rel: &str) -> PathBuf {
        Path::new(R).join(rel)
    }

    fn run(files: &[(&str, &str)], from: &str, to: &str, note: &str) -> Option<(String, usize)> {
        let plan = build(&ix(files), &p(from), &p(to));
        let text = files.iter().find(|f| f.0 == note).unwrap().1;
        let r = rewrite(text, &p(note), &plan);
        r.text.map(|t| (t, r.links))
    }

    fn out(files: &[(&str, &str)], from: &str, to: &str, note: &str) -> String {
        run(files, from, to, note).map_or_else(|| "UNCHANGED".into(), |r| r.0)
    }

    #[test]
    fn changed_lines_list_each_edited_line_old_and_new() {
        let f = [
            ("old.md", ""),
            ("n.md", "top\n  see [[old]] now\nmid\n[[old|x]]\n"),
        ];
        let plan = build(&ix(&f), &p("old.md"), &p("new.md"));
        assert_eq!(
            changed_lines(f[1].1, &p("n.md"), &plan),
            [
                (2, "see [[old]] now".into(), "see [[new]] now".into()),
                (4, "[[old|x]]".into(), "[[new|x]]".into()),
            ]
        );
        assert!(changed_lines("none", &p("n.md"), &plan).is_empty());
    }

    #[test]
    fn wiki_forms_keep_alias_heading_embed() {
        let f = [
            ("old.md", ""),
            (
                "n.md",
                "a [[old]] b [[old|Alias]] c [[Old#Head]] d ![[old]] e [[old.md]] f [[old#H|x]]",
            ),
        ];
        assert_eq!(
            out(&f, "old.md", "new name.md", "n.md"),
            "a [[new name]] b [[new name|Alias]] c [[new name#Head]] d ![[new name]] e [[new name.md]] f [[new name#H|x]]"
        );
        assert_eq!(run(&f, "old.md", "new.md", "n.md").unwrap().1, 6);
    }

    #[test]
    fn typst_paths_follow_a_file_and_a_folder() {
        let text = "#include \"ch/a.typ\"\n#import \"./lib.typ\": x\n#image(\"/img/p.png\")\n#image(\"gone.png\") img/p.png";
        let f = [
            ("ch/a.typ", "#image(\"../img/p.png\") #import \"b.typ\": y"),
            ("ch/b.typ", ""),
            ("lib.typ", ""),
            ("img/p.png", ""),
            ("main.typ", text),
        ];
        assert_eq!(
            out(&f, "ch/a.typ", "parts/one.typ", "main.typ"),
            text.replace("ch/a.typ", "parts/one.typ")
        );
        assert_eq!(
            out(&f, "ch/a.typ", "parts/deep/one.typ", "ch/a.typ"),
            "#image(\"../../img/p.png\") #import \"../../ch/b.typ\": y"
        );
        assert_eq!(out(&f, "ch", "parts", "ch/a.typ"), "UNCHANGED");
        assert_eq!(
            out(&f, "img", "pic \"q\"", "main.typ"),
            text.replace("\"/img/p.png", "\"/pic \\\"q\\\"/p.png")
        );
        assert_eq!(
            out(&f, "main.typ", "sub/main.typ", "main.typ"),
            text.replace("ch/a.typ", "../ch/a.typ")
                .replace("./lib.typ", "../lib.typ")
        );
        assert_eq!(
            out(&f, "lib.typ", "base.typ", "main.typ"),
            text.replace("./lib.typ", "./base.typ")
        );
        assert_eq!(build(&ix(&f), &p("img/p.png"), &p("q.png")).linking, 2);
    }

    #[test]
    #[ignore = "measurement"]
    fn measure_run_time_paths_in_a_thousand_files() {
        let text = "#image(\"figs/\" + n + \".png\") #image(name) #read(\"d/\" + n)\n".repeat(5);
        let names: Vec<String> = (0..1000).map(|i| format!("n/{i}.typ")).collect();
        let pics: Vec<String> = (0..500).map(|i| format!("m/{i}.png")).collect();
        let mut files: Vec<(&str, &str)> = names.iter().map(|n| (&**n, &*text)).collect();
        files.extend(pics.iter().map(|n| (&**n, "")));
        let index = ix(&files);
        for moved in [1, 500] {
            let wanted: Vec<_> = pics[..moved]
                .iter()
                .map(|n| (p(n), p(&n.replace("m/", "x/"))))
                .collect();
            let t = std::time::Instant::now();
            let plan = Plan::build(&index, &wanted);
            println!(
                "{moved} moved: {:?}, {} notes",
                t.elapsed(),
                plan.notes.len()
            );
        }
    }

    #[test]
    fn a_module_keeps_the_name_its_import_gave_it() {
        for (to, before, after) in [
            (
                "base.typ",
                "#import \"lib.typ\"\n#lib.f()",
                "#import \"base.typ\" as lib\n#lib.f()",
            ),
            (
                "my lib.typ",
                "#{ import \"lib.typ\"; lib.f() }",
                "#{ import \"my lib.typ\" as lib; lib.f() }",
            ),
            (
                "base.typ",
                "#import \"lib.typ\": f",
                "#import \"base.typ\": f",
            ),
            (
                "base.typ",
                "#import \"lib.typ\" as l: f",
                "#import \"base.typ\" as l: f",
            ),
            (
                "base.typ",
                "#import \"lib.typ\" as l",
                "#import \"base.typ\" as l",
            ),
            (
                "base.typ",
                "#import \"lib.typ\" as base",
                "#import \"base.typ\"",
            ),
            (
                "sub/lib.typ",
                "#import \"lib.typ\"",
                "#import \"sub/lib.typ\"",
            ),
        ] {
            let f = [("lib.typ", ""), ("main.typ", before)];
            assert_eq!(out(&f, "lib.typ", to, "main.typ"), after);
        }
    }

    #[test]
    fn a_typst_link_with_a_place_in_the_file_follows() {
        let f = [
            ("a.md", ""),
            ("b#c.md", ""),
            ("b", ""),
            ("main.typ", "#link(\"a.md#part\") #link(\"b#c.md\")"),
        ];
        assert_eq!(
            out(&f, "a.md", "n/x.md", "main.typ"),
            "#link(\"n/x.md#part\") #link(\"b#c.md\")"
        );
        assert_eq!(
            out(&f, "b#c.md", "d.md", "main.typ"),
            "#link(\"a.md#part\") #link(\"d.md\")"
        );
        assert_eq!(out(&f, "b", "e", "main.typ"), "UNCHANGED");
        let plan = build(&ix(&f), &p("a.md"), &p("x#y.md"));
        assert_eq!(rewrite(f[3].1, &p("main.typ"), &plan).skipped, 1);
    }

    #[test]
    fn typst_paths_built_at_run_time_stay_and_are_counted() {
        let text = "#image(\"figs/\" + n + \".png\") #image(name)";
        let f = [
            ("figs/a.png", ""),
            ("figs2/a.png", ""),
            ("s/lib.typ", text),
            ("lib.typ", text),
        ];
        let skipped = |from: &str, to: &str, note: &str| {
            let plan = build(&ix(&f), &p(from), &p(to));
            let r = rewrite(text, &p(note), &plan);
            assert!(r.text.is_none());
            assert_eq!(plan.linking, 0);
            assert_eq!(plan.notes.contains(&p(note)), r.skipped > 0);
            r.skipped
        };
        assert_eq!(skipped("figs/a.png", "figs/b.png", "lib.typ"), 1);
        assert_eq!(skipped("figs", "pics", "lib.typ"), 1);
        assert_eq!(skipped("figs2/a.png", "b.png", "lib.typ"), 0);
        assert_eq!(skipped("figs/a.png", "b.png", "s/lib.typ"), 0);
        assert_eq!(skipped("lib.typ", "lib2.typ", "lib.typ"), 0);
        assert_eq!(skipped("lib.typ", "t/lib.typ", "lib.typ"), 2);
        assert_eq!(skipped("s", "t", "s/lib.typ"), 0);
    }

    #[test]
    fn a_typst_note_with_an_open_bracket_is_left_alone_and_counted() {
        let prose = "The call image(\"b.png\") shows b. We import \"lib.typ\" here.\n";
        for open in [
            "#figure(image(\"a.png\"), caption: [x]\n\n",
            "#{\n  let x = 1\n\n",
            "#f(x]\n\n",
        ] {
            let text = format!("#import \"lib.typ\"\n#image(\"b.png\")\n{open}{prose}");
            let f = [
                ("a.png", ""),
                ("b.png", ""),
                ("lib.typ", ""),
                ("n.typ", &text),
            ];
            for (from, to) in [("lib.typ", "base.typ"), ("b.png", "c.png")] {
                let plan = build(&ix(&f), &p(from), &p(to));
                let r = rewrite(&text, &p("n.typ"), &plan);
                assert_eq!((r.text, r.links), (None, 0), "{text}");
                assert!(r.skipped > 0 && r.unclosed, "{text}");
            }
        }
        let text = "Prices in [0, 1) and 5\" ] or ) here #image(\"b.png\")\n";
        let f = [("b.png", ""), ("n.typ", text)];
        let plan = build(&ix(&f), &p("b.png"), &p("c.png"));
        let r = rewrite(text, &p("n.typ"), &plan);
        assert_eq!((r.links, r.skipped, r.unclosed), (1, 0, false));
    }

    #[test]
    fn an_item_that_could_not_be_moved_leaves_the_plan() {
        let f = [("a.png", ""), ("b.png", ""), ("n.typ", "#image(\"a\" + x)")];
        let moves = [(p("a.png"), p("d/a.png")), (p("b.png"), p("d/b.png"))];
        let mut plan = Plan::build(&ix(&f), &moves);
        let skipped = |plan: &Plan| rewrite(f[2].1, &p("n.typ"), plan).skipped;
        assert_eq!((plan.names.len(), skipped(&plan)), (2, 1));
        plan.stays(&p("a.png"));
        assert_eq!(
            (plan.names.clone(), skipped(&plan)),
            (vec![p("b.png").to_string_lossy().into_owned()], 0)
        );
        plan.stays(&p("a.png"));
        assert_eq!(plan.names.len(), 1);
    }

    #[test]
    fn a_typst_path_out_of_its_workspace_folder_is_not_written() {
        let text = "#image(\"p.png\")";
        let mut ix = ix(&[("p.png", ""), ("main.typ", text)]);
        ix.set_roots(vec![PathBuf::from(R), PathBuf::from("/other")]);
        let plan = build(&ix, &p("p.png"), Path::new("/other/p.png"));
        let r = rewrite(text, &p("main.typ"), &plan);
        assert_eq!((r.text, r.links, r.skipped), (None, 0, 1));
    }

    #[test]
    fn table_escaped_pipe_and_spaces() {
        let f = [("old.md", ""), ("n.md", "| [[ old \\| al ]] |")];
        assert_eq!(out(&f, "old.md", "new.md", "n.md"), "| [[ new \\| al ]] |");
    }

    #[test]
    fn other_unicode_form_and_trailing_space_names() {
        let f = [
            ("Gru\u{308}n.md", ""),
            ("Trail .md", ""),
            ("n.md", "[[Gr\u{fc}n]] [[Trail]]"),
        ];
        assert_eq!(
            out(&f, "Gru\u{308}n.md", "Blau.md", "n.md"),
            "[[Blau]] [[Trail]]"
        );
        assert_eq!(
            out(&f, "Trail .md", "Spur.md", "n.md"),
            "[[Gr\u{fc}n]] [[Spur]]"
        );
    }

    #[test]
    fn path_style_stays_a_path() {
        let f = [
            ("a/old.md", ""),
            ("n.md", "[[a/old]] [[a/old|x]] ![[a/old.md]]"),
        ];
        assert_eq!(
            out(&f, "a/old.md", "b/old.md", "n.md"),
            "[[b/old]] [[b/old|x]] ![[b/old.md]]"
        );
        assert_eq!(
            out(&f, "a", "c", "n.md"),
            "[[c/old]] [[c/old|x]] ![[c/old.md]]"
        );
    }

    #[test]
    fn short_name_stays_short_unless_ambiguous() {
        let f = [("a/old.md", ""), ("n.md", "[[old]]")];
        assert_eq!(out(&f, "a/old.md", "b/old.md", "n.md"), "UNCHANGED");
        assert_eq!(out(&f, "a/old.md", "b/new.md", "n.md"), "[[new]]");
        let g = [("a/old.md", ""), ("c/new.md", ""), ("n.md", "[[old]]")];
        assert_eq!(out(&g, "a/old.md", "b/new.md", "n.md"), "[[b/new]]");
        let h = [
            ("a/old.md", ""),
            ("c/old.md", ""),
            ("n.md", "[[a/old]] [[c/old]]"),
        ];
        assert_eq!(
            out(&h, "a/old.md", "b/old.md", "n.md"),
            "[[b/old]] [[c/old]]"
        );
    }

    #[test]
    fn moved_notes_of_one_name_see_each_other() {
        let f = [
            ("z/index.md", ""),
            ("work/a/index.md", ""),
            ("n.md", "[[index]]"),
        ];
        let to = |rel: &str, new: &str| (p(rel), p(new));
        let both = [to("z", "archive/z"), to("work/a", "archive/a")];
        let mut plan = Plan::build(&ix(&f), &both);
        let new = |plan: &Plan| rewrite(f[2].1, &p("n.md"), plan).text;
        assert_eq!(new(&plan).as_deref(), Some("[[archive/z/index]]"));
        plan.stays(&p("work/a"));
        assert_eq!(new(&plan).as_deref(), Some("[[archive/z/index]]"));

        let one = [("d/index.md", ""), ("d/s/index.md", ""), f[2]];
        assert_eq!(out(&one, "d", "archive/d", "n.md"), "UNCHANGED");
        let two = [("z/a.md", ""), ("work/a.png", ""), ("n.md", "[[a]]")];
        let both = [to("z", "archive/z"), to("work", "archive/work")];
        let plan = Plan::build(&ix(&two), &both);
        assert_eq!(rewrite(two[2].1, &p("n.md"), &plan).text, None);
    }

    #[test]
    fn markdown_links_are_relative_and_encoded() {
        let f = [
            ("d/old.md", ""),
            (
                "d/n.md",
                "[t](old.md) [u](./old.md#h) ![i](<old.md>) [e](https://x/old.md)",
            ),
        ];
        assert_eq!(
            out(&f, "d/old.md", "d/my new.md", "d/n.md"),
            "[t](my%20new.md) [u](./my%20new.md#h) ![i](<my new.md>) [e](https://x/old.md)"
        );
        assert_eq!(
            out(&f, "d/old.md", "e/old.md", "d/n.md"),
            "[t](../e/old.md) [u](../e/old.md#h) ![i](<../e/old.md>) [e](https://x/old.md)"
        );
    }

    #[test]
    fn a_hand_written_link_with_spaces_is_rewritten_encoded() {
        let f = [
            ("d/Datenmodell · Entitäten.md", ""),
            (
                "n.md",
                "[t](./d/Datenmodell · Entitäten.md#Teil zwei \"x\") ![](<d/Datenmodell · Entitäten.md>)",
            ),
        ];
        assert_eq!(
            out(&f, "d/Datenmodell · Entitäten.md", "d/Neu · Ä.md", "n.md"),
            "[t](./d/Neu%20·%20Ä.md#Teil%20zwei \"x\") ![](<d/Neu · Ä.md>)"
        );
    }

    #[test]
    fn a_guessed_link_with_spaces_is_never_rewritten() {
        let f = [
            ("notes/Old.md", ""),
            (
                "n.md",
                "[a](see notes/Old.md) [b](notes/Old.md) [c](../see notes/Old.md)",
            ),
        ];
        assert_eq!(
            out(&f, "notes/Old.md", "notes/New.md", "n.md"),
            "[a](see notes/Old.md) [b](notes/New.md) [c](../see notes/Old.md)"
        );
        let f = [
            ("My Dir/Old File.md", ""),
            (
                "x/n.md",
                "[a](My Dir/old file.md) [b](../My Dir/Old File.md) [c](Old File.md)",
            ),
        ];
        assert_eq!(
            out(&f, "My Dir/Old File.md", "My Dir/New.md", "x/n.md"),
            "[a](../My%20Dir/New.md) [b](../My%20Dir/New.md) [c](../My%20Dir/New.md)"
        );
    }

    #[test]
    fn the_heading_of_a_link_with_spaces_is_encoded_too() {
        let f = [
            ("a b.md", ""),
            (
                "n.md",
                "[t](a b.md#Part (x)) [u](a b.md#50% done 'y') [v](a%20b.md#Part)",
            ),
        ];
        assert_eq!(
            out(&f, "a b.md", "Neu.md", "n.md"),
            "[t](Neu.md#Part%20%28x%29) [u](Neu.md#50%%20done 'y') [v](Neu.md#Part)"
        );
    }

    #[test]
    fn relative_wiki_links() {
        let f = [
            ("a/old.md", ""),
            ("b/n.md", "[[../a/old]] [[../a/old.md|x]]"),
        ];
        assert_eq!(
            out(&f, "a/old.md", "a/new.md", "b/n.md"),
            "[[../a/new]] [[../a/new.md|x]]"
        );
    }

    #[test]
    fn code_is_untouched() {
        let f = [
            ("old.md", ""),
            (
                "n.md",
                "`[[old]]` [[old]]\n\n```\n[[old]]\n```\n\n    [[old]]\n\n``a `[[old]]` b``",
            ),
        ];
        assert_eq!(
            out(&f, "old.md", "new.md", "n.md"),
            "`[[old]]` [[new]]\n\n```\n[[old]]\n```\n\n    [[old]]\n\n``a `[[old]]` b``"
        );
    }

    #[test]
    fn alias_links_and_other_targets_are_kept() {
        let f = [
            ("old.md", "---\naliases: [Nick]\n---\n"),
            ("other.md", ""),
            ("n.md", "[[Nick]] [[other]] [[nothing]]"),
        ];
        assert_eq!(out(&f, "old.md", "new.md", "n.md"), "UNCHANGED");
    }

    #[test]
    fn heading_line_and_crlf_offsets() {
        let f = [
            ("old.md", ""),
            ("n.md", "# See [[old]]\r\ntext [[old]]\r\n"),
        ];
        assert_eq!(
            out(&f, "old.md", "new.md", "n.md"),
            "# See [[new]]\r\ntext [[new]]\r\n"
        );
    }

    #[test]
    fn files_and_embeds() {
        let f = [
            ("img/pic.png", ""),
            ("n.md", "![[pic.png]] ![p](img/pic.png)"),
        ];
        assert_eq!(
            out(&f, "img/pic.png", "img/photo.png", "n.md"),
            "![[photo.png]] ![p](img/photo.png)"
        );
    }

    #[test]
    fn moved_note_fixes_its_own_relative_links() {
        let f = [
            ("a/x.md", "[t](y.md) [[y]] [[../b/z]]"),
            ("a/y.md", ""),
            ("b/z.md", ""),
        ];
        let plan = build(&ix(&f), &p("a/x.md"), &p("c/x.md"));
        assert_eq!(
            rewrite(f[0].1, &p("a/x.md"), &plan).text.unwrap(),
            "[t](../a/y.md) [[y]] [[../b/z]]"
        );
        let plan = build(&ix(&f), &p("a"), &p("c/a"));
        assert_eq!(
            rewrite(f[0].1, &p("a/x.md"), &plan).text.unwrap(),
            "[t](y.md) [[y]] [[../../b/z]]"
        );
        assert_eq!(plan.linking, 0);
    }

    #[test]
    fn plan_does_not_count_links_that_stay() {
        let f = [("a/old.md", ""), ("n.md", "[[old]]"), ("m.md", "[[a/old]]")];
        let plan = build(&ix(&f), &p("a/old.md"), &p("b/old.md"));
        assert_eq!(plan.linking, 1);
    }

    #[test]
    fn plan_counts_linking_notes() {
        let f = [
            ("old.md", ""),
            ("a.md", "[[old]]"),
            ("b.md", "[[old]] [[old]]"),
            ("c.md", "[[zzz]]"),
        ];
        let plan = build(&ix(&f), &p("old.md"), &p("new.md"));
        assert_eq!((plan.linking, plan.notes.len()), (2, 2));
    }

    fn renamed(dir: &Path, note: &[u8]) -> (PathBuf, Plan) {
        let (old, new, n) = (dir.join("old.md"), dir.join("new.md"), dir.join("n.md"));
        std::fs::write(&old, "x").unwrap();
        std::fs::write(&n, note).unwrap();
        let mut index = Index::new();
        index.set_roots(vec![dir.to_path_buf()]);
        for path in [&old, &n] {
            let scan = scan_markdown(&std::fs::read_to_string(path).unwrap());
            index.insert(
                path.clone(),
                0,
                path.file_name().unwrap().to_string_lossy().into_owned(),
                FileKind::Markdown,
                Some(crate::index::NoteData {
                    mtime_ms: 1,
                    size: 1,
                    scan,
                }),
            );
        }
        let plan = build(&index, &old, &new);
        std::fs::rename(&old, &new).unwrap();
        (n, plan)
    }

    #[test]
    fn rewrite_file_keeps_crlf_and_bom() {
        let t = tempfile::tempdir().unwrap();
        let (n, plan) = renamed(t.path(), b"\xEF\xBB\xBFa [[old]]\r\nb\r\n");
        let done = || rewrite_file(&n, &plan).map(|r| (r.links, r.skipped));
        assert_eq!(done().unwrap(), (1, 0));
        assert_eq!(
            std::fs::read(&n).unwrap(),
            b"\xEF\xBB\xBFa [[new]]\r\nb\r\n"
        );
        assert_eq!(done().unwrap(), (0, 0));
    }

    #[test]
    fn rewrite_file_refuses_a_note_that_grew_huge() {
        let t = tempfile::tempdir().unwrap();
        let (n, plan) = renamed(t.path(), b"[[old]]\n");
        let file = std::fs::OpenOptions::new().write(true).open(&n).unwrap();
        file.set_len(crate::index::MAX_NOTE_BYTES + 1).unwrap();
        drop(file);
        let e = rewrite_file(&n, &plan).map(|r| r.links).unwrap_err();
        assert_eq!(e.to_string(), "file is too large to open");
    }

    #[test]
    fn unwritable_names_are_skipped_and_counted() {
        let f = [
            ("old.md", ""),
            ("n.md", "[[old]] [t](old.md) ![i](<old.md>)"),
        ];
        let plan = build(&ix(&f), &p("old.md"), &p("a#b|c.md"));
        let r = rewrite(f[1].1, &p("n.md"), &plan);
        assert_eq!((r.skipped, r.links), (1, 2));
        assert_eq!(r.text.unwrap(), "[[old]] [t](a%23b|c.md) ![i](<a#b|c.md>)");
        let plan = build(&ix(&f), &p("old.md"), &p("a>b.md"));
        let r = rewrite(f[1].1, &p("n.md"), &plan);
        assert_eq!((r.skipped, r.links), (1, 2));
        assert!(r.text.unwrap().contains("[t](a%3Eb.md)"));
    }

    #[test]
    fn rel_path_without_common_start_is_none() {
        assert_eq!(
            rel_path(Path::new("a/b"), Path::new("a/c")).as_deref(),
            Some("../c")
        );
        assert_eq!(rel_path(Path::new("a/b"), Path::new("c")), None);
    }

    #[test]
    fn spans_that_do_not_fit_never_panic() {
        let f = [("old.md", ""), ("n.md", "[[old]] äöü [[old]]")];
        let plan = build(&ix(&f), &p("old.md"), &p("new.md"));
        assert_eq!(rewrite("[[old]]", &p("n.md"), &plan).links, 1);
        assert_eq!(rewrite("", &p("n.md"), &plan).links, 0);
        assert_eq!(
            rewrite("[[old]] äöü [[old]]", &p("other.md"), &plan).links,
            0
        );
    }

    #[test]
    fn a_note_written_or_deleted_right_before_the_swap_is_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let (n, plan) = renamed(t.path(), b"[[old]]");
        let e = rewrite_file_with(&n, &plan, || std::fs::write(&n, "typed [[old]]").unwrap());
        assert_eq!(e.unwrap_err().to_string(), "changed meanwhile");
        assert_eq!(std::fs::read_to_string(&n).unwrap(), "typed [[old]]");
        assert!(rewrite_file_with(&n, &plan, || std::fs::remove_file(&n).unwrap()).is_err());
        assert!(!n.exists(), "not created again");
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn rewrite_file_refuses_read_only_and_symlinks() {
        let t = tempfile::tempdir().unwrap();
        let (n, plan) = renamed(t.path(), b"[[old]]");
        let mut perm = std::fs::metadata(&n).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&n, perm.clone()).unwrap();
        assert!(rewrite_file(&n, &plan).is_err());
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(&n, perm).unwrap();
        assert_eq!(std::fs::read_to_string(&n).unwrap(), "[[old]]");
        #[cfg(unix)]
        {
            let real = t.path().join("real.md");
            std::fs::rename(&n, &real).unwrap();
            std::os::unix::fs::symlink(&real, &n).unwrap();
            assert!(rewrite_file(&n, &plan).is_err());
            assert_eq!(std::fs::read_to_string(&real).unwrap(), "[[old]]");
        }
    }

    #[test]
    #[ignore]
    fn plan_build_speed() {
        let mut files: Vec<(String, String)> = Vec::new();
        for i in 0..3000 {
            let links: String = (0..20)
                .map(|k| format!("[[note {}]] ", (i * 7 + k * 13) % 3000))
                .collect();
            files.push((format!("d{}/note {i}.md", i % 30), links));
        }
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let index = ix(&refs);
        let t = std::time::Instant::now();
        let plan = build(&index, &p("d1/note 1.md"), &p("d1/renamed.md"));
        eprintln!(
            "Plan::build file: {:?}, {} linking",
            t.elapsed(),
            plan.linking
        );
        let t = std::time::Instant::now();
        let plan = build(&index, &p("d1"), &p("e1"));
        eprintln!(
            "Plan::build folder of 100 notes: {:?}, {} notes",
            t.elapsed(),
            plan.notes.len()
        );
    }

    #[cfg(feature = "excalidraw")]
    #[test]
    fn relink_excalidraw_stems_and_extensions() {
        let index = ix(&[
            ("diagram.excalidraw.md", ""),
            ("raw.excalidraw", "{}"),
            (
                "host.md",
                "![[diagram]] [[diagram.excalidraw]] [[diagram.excalidraw.md]] ![[raw]] ![[raw.excalidraw]]",
            ),
        ]);
        let plan = build(
            &index,
            &p("diagram.excalidraw.md"),
            &p("arch.excalidraw.md"),
        );
        assert_eq!(plan.notes, vec![p("host.md")]);
        let r = rewrite(
            "![[diagram]] [[diagram.excalidraw]] [[diagram.excalidraw.md]] ![[raw]] ![[raw.excalidraw]]",
            &p("host.md"),
            &plan,
        );
        assert_eq!(
            r.text.as_deref(),
            Some(
                "![[arch]] [[arch.excalidraw]] [[arch.excalidraw.md]] ![[raw]] ![[raw.excalidraw]]"
            )
        );

        let plan_raw = build(&index, &p("raw.excalidraw"), &p("shape.excalidraw"));
        let r2 = rewrite("![[raw]] ![[raw.excalidraw]]", &p("host.md"), &plan_raw);
        assert_eq!(r2.text.as_deref(), Some("![[shape]] ![[shape.excalidraw]]"));
    }
}
